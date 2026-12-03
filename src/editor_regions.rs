//! Conservative source-visible top-level region controls.
//! No preprocessing or execution. Fail closed on unsupported lexical constructs.
use crate::mcp::MAX_SOURCE;

const OPEN: &str = "# region ";
const DISABLED: &str = "[disabled] ";
const END: &str = "# endregion";
const PREFIX: &str = "#| ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub name: String,
    /// Zero-based physical opening and closing line numbers.
    pub start: usize,
    pub end: usize,
    pub enabled: bool,
}

/// Discover only complete, unambiguous top-level regions in a UTF-8 source.
pub fn discover(source: &str) -> Result<Vec<Region>, &'static str> {
    if source.len() > MAX_SOURCE { return Err("Source exceeds 64 KiB"); }
    // Avoid scanning ordinary sources which do not use region markers at all.
    if !source.lines().any(|line| line.starts_with(OPEN) || line.trim_end()==END) {
        return Ok(Vec::new());
    }
    let mut regions = Vec::new();
    let mut pending: Option<Region> = None;
    let mut lexer = Lex::default();
    let mut previous: Option<Statement> = None;
    let mut boundary = false;
    for (index,line) in source.split_inclusive('\n').enumerate() {
        let body = line.trim_end_matches('\n').trim_end_matches('\r');
        // Disabled content is explicitly stored as comments, not parsed as code.
        if pending.as_ref().is_some_and(|r|!r.enabled) {
            if body.trim_end_matches([' ','\t'])==END {
                let mut region=pending.take().expect("pending");
                region.end=index;
                regions.push(region);
                boundary=true;
            } else if !body.starts_with(PREFIX) {
                return Err("Disabled region contains an unprefixed line");
            }
            continue;
        }
        let neutral=lexer.neutral();
        if neutral && body.trim_end_matches([' ','\t'])==END {
            let Some(mut region)=pending.take() else{return Err("Unmatched # endregion");};
            if previous.as_ref().is_some_and(Statement::incomplete) {
                return Err("Region ends inside an incomplete statement");
            }
            region.end=index;
            regions.push(region);
            boundary=true;
            continue;
        }
        if neutral {
            if let Some(raw)=body.strip_prefix(OPEN) {
                if pending.is_some(){return Err("Nested regions are not supported");}
                if previous.as_ref().is_some_and(Statement::incomplete){
                    return Err("Region begins inside an incomplete statement");
                }
                let (enabled,name)=match raw.strip_prefix(DISABLED){
                    Some(name)=>(false,name),None=>(true,raw),
                };
                if name.trim().is_empty(){return Err("Region name is empty");}
                pending=Some(Region{name:name.trim().to_owned(),start:index,end:index,enabled});
                boundary=true;
                continue;
            }
        }
        // A region boundary cannot split a suite or attach a continuation clause
        // to an unrelated preceding statement. Comments and blank lines are free.
        let code=body.trim_start_matches([' ','\t','\x0c']);
        if neutral && !code.is_empty() && !code.starts_with('#') {
            if boundary && (code.len()!=body.len() || is_clause(code)){
                return Err("Region boundary splits a Python suite or clause");
            }
            boundary=false;
            previous=Some(Statement{decorator:code.starts_with('@'),last:0});
        }
        let last=lexer.line(body.as_bytes())?;
        if let (Some(statement),Some(last))=(&mut previous,last){statement.last=last;}
    }
    if pending.is_some(){return Err("Unclosed region");}
    if !lexer.neutral(){return Err("Unclosed Python lexical construct");}
    Ok(regions)
}

/// Toggle an exact physical region. The caller must enforce source revision.
/// Re-discover the output before returning so malformed state is not committed.
pub fn set_enabled(source: &str, start: usize, enabled: bool) -> Result<String, &'static str> {
    let regions=discover(source)?;
    let region=regions.iter().find(|r|r.start==start).ok_or("Unknown region")?;
    if region.enabled==enabled{return Ok(source.to_owned());}
    let mut output=String::with_capacity(source.len());
    for (index,line) in source.split_inclusive('\n').enumerate(){
        if index==region.start {
            let tail=line.strip_prefix(OPEN).ok_or("Invalid region marker")?;
            output.push_str(OPEN);
            if enabled{output.push_str(tail.strip_prefix(DISABLED).ok_or("Missing disabled marker")?);}
            else{output.push_str(DISABLED);output.push_str(tail);}
        }else if index>region.start&&index<region.end{
            if enabled{output.push_str(line.strip_prefix(PREFIX).ok_or("Missing disabled line prefix")?);}
            else{output.push_str(PREFIX);output.push_str(line);}
        }else{output.push_str(line);}
        if output.len()>MAX_SOURCE{return Err("Region edit exceeds 64 KiB");}
    }
    let observed=discover(&output)?;
    if observed.len()!=regions.len() || observed.iter().zip(regions.iter()).any(|(a,b)|
        a.start!=b.start||a.end!=b.end||a.name!=b.name||a.enabled!=if b.start==start{enabled}else{b.enabled}){
        return Err("Region edit changes another region");
    }
    Ok(output)
}

/// Transform the region and remap the editor selection in character coordinates.
pub fn transform(source:&str,start:usize,enabled:bool,anchor:usize,cursor:usize)
    -> Result<crate::editor_comments::Edit,&'static str>{
    let count=source.chars().count();
    if anchor>count||cursor>count{return Err("Invalid editor selection");}
    let regions=discover(source)?;
    let region=regions.iter().find(|r|r.start==start).ok_or("Unknown region")?;
    let result=set_enabled(source,start,enabled)?;
    let map=|position|if enabled==region.enabled{position}else{map_position(source,region,enabled,position)};
    Ok(crate::editor_comments::Edit{source:result,anchor:map(anchor),cursor:map(cursor)})
}

fn map_position(source:&str,region:&Region,enabled:bool,index:usize)->usize{
    let mut offset=0usize;
    let mut delta=0isize;
    for (line,text) in source.split_inclusive('\n').enumerate(){
        let len=text.chars().count();
        let change=if line==region.start{Some((OPEN.len(),DISABLED.len()))}
            else if line>region.start&&line<region.end{Some((0,PREFIX.len()))}else{None};
        if let Some((at,size))=change{
            let at=offset+at;
            if index<at{break;}
            if enabled&&index<at+size{return (at as isize+delta) as usize;}
            delta+=if enabled{-(size as isize)}else{size as isize};
        }
        offset+=len;
    }
    (index as isize+delta) as usize
}

struct Statement { decorator:bool,last:u8 }
impl Statement{
    fn incomplete(&self)->bool{self.decorator||self.last==b':'}
}

fn is_clause(code:&str)->bool{
    let word=code.split(|c:char|!(c=='_'||c.is_alphanumeric())).next().unwrap_or("");
    matches!(word,"elif"|"else"|"except"|"finally")
}

#[derive(Default)]
struct Lex{
    quote:Option<(u8,bool)>,
    brackets:Vec<u8>,
    continued:bool,
}
impl Lex{
    fn neutral(&self)->bool{self.quote.is_none()&&self.brackets.is_empty()&&!self.continued}

    fn line(&mut self,bytes:&[u8])->Result<Option<u8>, &'static str>{
        self.continued=false;
        let mut i=0;
        let mut last=None;
        while i<bytes.len(){
            let b=bytes[i];
            if let Some((q,triple))=self.quote{
                if b==b'\\'{
                    if i+1==bytes.len(){self.continued=true;i+=1;}
                    else{i+=2;}
                }else if b==q{
                    if !triple||bytes.get(i..i+3)==Some(&[q,q,q]){
                        self.quote=None;i+=if triple{3}else{1};last=Some(q);
                    }else{i+=1;}
                }else{i+=1;}
                continue;
            }
            match b{
                b'#'=>break,
                b' '|b'\t'|b'\x0c'=>i+=1,
                b'\''|b'"'=>{
                    // Interpolated strings have Python-version-specific nested
                    // expression tokenization. Refuse rather than guess.
                    let mut start=i;
                    while start>0&&bytes[start-1].is_ascii_alphabetic(){start-=1;}
                    let prefix=&bytes[start..i];
                    if !prefix.is_empty()&&prefix.len()<=2&&prefix.iter().any(|p|matches!(p,b'f'|b'F'|b't'|b'T')){
                        return Err("Regions with interpolated strings are not supported yet");
                    }
                    let triple=bytes.get(i..i+3)==Some(&[b,b,b]);
                    self.quote=Some((b,triple));i+=if triple{3}else{1};last=Some(b);
                }
                b'('|b'['|b'{'=>{
                    if self.brackets.len()>=256{return Err("Python nesting exceeds region scanner limit");}
                    self.brackets.push(b);last=Some(b);i+=1;
                }
                b')'|b']'|b'}'=>{
                    let expected=match b{b')'=>b'(',b']'=>b'[',_=>b'{'};
                    if self.brackets.pop()!=Some(expected){return Err("Unmatched Python bracket");}
                    last=Some(b);i+=1;
                }
                b'\\'=>{
                    if i+1!=bytes.len(){return Err("Ambiguous Python line continuation");}
                    self.continued=true;i+=1;
                }
                _=>{last=Some(b);i+=1;}
            }
        }
        if self.quote.is_some_and(|(_,triple)|!triple)&&!self.continued{
            return Err("Unclosed Python string");
        }
        Ok(last)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn exact_roundtrip_and_duplicate_names(){
        let s="# region Hulpfuncties  \r\ndef café():\r\n    # existing\r\n    return 3\r\n\r\n# endregion\r\n# region Hulpfuncties\r\nx = 2\r\n# endregion";
        let r=discover(s).unwrap();
        assert_eq!(r.len(),2);
        let off=set_enabled(s,r[0].start,false).unwrap();
        assert!(off.starts_with("# region [disabled] Hulpfuncties  \r\n#| def café():\r\n#|     # existing"));
        assert!(!discover(&off).unwrap()[0].enabled);
        assert!(discover(&off).unwrap()[1].enabled);
        assert_eq!(set_enabled(&off,r[0].start,true).unwrap(),s);
        assert_eq!(set_enabled(&off,r[0].start,false).unwrap(),off);
    }
    #[test]
    fn markers_inside_strings_and_continuations_are_not_regions(){
        let s="text = r\"\"\"\n# region fake\n# endregion\n\"\"\"\nvalue = (\n# region ignored\n1\n# endregion\n)\n# region Real\nvalue = 2\n# endregion\n";
        let r=discover(s).unwrap();
        assert_eq!(r.len(),1);assert_eq!(r[0].name,"Real");
        let off=set_enabled(s,r[0].start,false).unwrap();
        assert!(off.contains("# region fake\n# endregion"));
        assert_eq!(set_enabled(&off,r[0].start,true).unwrap(),s);
    }
    #[test]
    fn reject_unsafe_boundaries_and_malformed_regions(){
        for s in [
            "# region A\n# region B\nx=1\n# endregion\n# endregion",
            "# region A\nx=1", "# endregion",
            "# region [disabled] A\nx=1\n# endregion",
            "if True:\n# region A\n    x=1\n# endregion",
            "# region A\nif True:\n# endregion\n    x=1",
            "# region A\nif True:\n    x=1\n# endregion\nelse:\n    x=2",
            "@decorator\n# region A\ndef f():\n    pass\n# endregion",
            "# region A\nx=f'{1}'\n# endregion",
            "# region A\nx=(1\n# endregion",
        ]{assert!(discover(s).is_err(),"{s}");}
    }
    #[test]
    fn remap_reverse_selection_and_unicode(){
        let s="# region A\n# café\nx=1\n# endregion\nlast";
        let anchor=s.chars().count();
        let cursor=s.find("# café").unwrap();
        let off=transform(s,0,false,anchor,cursor).unwrap();
        assert_eq!(off.anchor,off.source.chars().count());
        assert_eq!(off.cursor,cursor+DISABLED.len()+PREFIX.len());
        let on=transform(&off.source,0,true,off.anchor,off.cursor).unwrap();
        assert_eq!((on.source,on.anchor,on.cursor),(s.to_owned(),anchor,cursor));
    }
    #[test]
    fn source_cap_and_unknown_region(){
        let s=format!("# region A\n{}\n# endregion", "x".repeat(MAX_SOURCE-25));
        assert!(s.len()<=MAX_SOURCE);
        assert!(set_enabled(&s,0,false).is_err());
        assert!(set_enabled("# region A\nx=1\n# endregion",1,false).is_err());
    }
}
