//! Admission-only scalar checks; original expressions are forwarded unchanged.
//! This is not a CAD expression engine. Only the reviewed arithmetic subset
//! needed for explicitly reviewed scalar declarations and associative lengths is admitted.
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

const MAX_PARAMS:usize=8;
const MAX_DIM:f64=1000.;
const MAX_COORD:f64=10000.;
const MAX_EXPR_BYTES:usize=128;
const MAX_DEPTH:usize=16;

#[derive(Clone)]
struct Parameter{
    scalar:Scalar,
    expression:String,
    uses:BTreeSet<String>,
}
impl Parameter{
    fn matches(&self,value:&Value)->bool{
        if self.uses.is_empty(){value.as_f64()==Some(self.scalar.value)}else{self.scalar.matches(value)}
    }
}
pub(in crate::process_transport::solidcraft_stage::named) struct Declaration{
    name:String,
    parameter:Parameter,
}
#[derive(Default)]
pub(super) struct Parameters{
    values:BTreeMap<String,Parameter>,
    referenced:BTreeSet<String>,
}

impl Parameters{
    pub(super) fn declaration(&self,params:&serde_json::Map<String,Value>,variants:&[Value])->Option<Declaration>{
        if params.len()!=3||self.values.len()>=MAX_PARAMS{return None;}
        let name=params.get("name")?.as_str()?;
        let unit=params.get("unit")?.as_str()?;
        let length_unit=match unit{"mm"=>true,""=>false,_=>return None};
        if !identifier(name)||!name.ends_with(if length_unit{"_mm"}else{"_ratio"})||self.values.contains_key(name){return None;}
        let input=params.get("expression")?;
        let (scalar,original,uses,kind)=if let Some(n)=input.as_f64(){
            let (n,kind)=if length_unit&&n<=0.{(signed_length(n)?,"signed_length")}else{(length(n)?,if length_unit{"length"}else{"ratio"})};
            (Scalar::new(n,length_unit)?,input.to_string(),BTreeSet::new(),kind)
        }else if length_unit{
            let original=input.as_str()?;
            let (n,uses)=expression(original,&self.values)?;
            (Scalar::new(length(n)?,true)?,original.to_owned(),uses,"length_expr")
        }else{return None;};
        if !variants.iter().any(|v|*v==json!({"name":"identifier","expression":kind,"unit":unit})){return None;}
        Some(Declaration{name:name.to_owned(),parameter:Parameter{scalar,expression:original,uses}})
    }

    pub(super) fn confirm(&mut self,declaration:Declaration,reply:&Value)->Option<()>{
        let Declaration{name,parameter}=declaration;
        if self.values.len()>=MAX_PARAMS||self.values.contains_key(&name)||reply.as_object()?.len()!=4
            ||reply["name"]!=name||reply["unit"]!=parameter.scalar.unit()
            ||!parameter.matches(&reply["value"])||!parameter.matches(&reply["display_value"]){return None;}
        self.values.insert(name,parameter);
        Some(())
    }

    pub(super) fn length_ref(&self,v:&Value,refs:&mut BTreeSet<String>)->Option<()>{
        if let Some(n)=v.as_f64(){length(n)?;return Some(());}
        let name=v.as_str()?;
        let scalar=self.values.get(name)?.scalar;
        if !scalar.length{return None;}
        length(scalar.value)?;
        refs.insert(name.to_owned());
        Some(())
    }

    /// A reviewed dimensional expression, forwarded unchanged to SolidCraft.
    pub(super) fn length_expr(&self,v:&Value,refs:&mut BTreeSet<String>)->Option<()>{
        if let Some(n)=v.as_f64(){length(n)?;return Some(());}
        let (n,used)=expression(v.as_str()?,&self.values)?;
        length(n)?;
        refs.extend(used);
        Some(())
    }

    pub(super) fn point_expr(&self,v:&Value,refs:&mut BTreeSet<String>)->Option<()>{
        self.coordinate_expr(v,3,refs)
    }

    pub(super) fn coordinate_expr(&self,v:&Value,dimensions:usize,refs:&mut BTreeSet<String>)->Option<()>{
        let rows=v.as_array()?;
        if rows.len()!=dimensions{return None;}
        for row in rows{
            if let Some(n)=row.as_f64(){bounded(n)?;continue;}
            let (n,used)=expression(row.as_str()?,&self.values)?;
            bounded(n)?;
            refs.extend(used);
        }
        Some(())
    }

    pub(super) fn record_references(&mut self,refs:BTreeSet<String>){self.referenced.extend(refs);}
    pub(super) fn empty(&self)->bool{self.values.is_empty()}

    /// Compare only actual typed user rows, preserving the declaration's
    /// symbolic expression and exact parameter dependency inventory.
    pub(super) fn snapshot(&self,table:&Value)->Option<Value>{
        let mut rows=BTreeMap::new();
        for row in table["parameters"].as_array()?{
            if row["source"]!="user"{continue;}
            let name=row["name"].as_str()?;
            let parameter=self.values.get(name)?;
            let scalar=parameter.scalar;
            let actual_expression=row["expression"].as_str()?;
            let actual_uses=identifiers(&row["uses"])?;
            if row["unit"]!=scalar.unit()||row.get("error")? != &Value::Null
                ||!parameter.matches(&row["value"])||!parameter.matches(&row["display_value"])
                ||actual_uses!=parameter.uses{return None;}
            if parameter.uses.is_empty(){
                if actual_expression.parse::<f64>().ok()!=Some(scalar.value){return None;}
            }else{
                // Whitespace formatting may vary; never accept substitution
                // of a literal for the original associative expression.
                if actual_expression.replace(' ',"")!=parameter.expression.replace(' ',""){return None;}
            }
            let ids=identifiers(&row["used_by"])?;
            if self.referenced.contains(name)&&ids.is_empty(){return None;}
            if self.values.iter().any(|(dependent,p)|p.uses.contains(name)&&!ids.contains(dependent)){return None;}
            let mut observed=json!({"name":name,"value":row["value"],"unit":scalar.unit(),
                "expression":row["expression"],"used_by":ids});
            if !actual_uses.is_empty(){observed["uses"]=json!(actual_uses);}
            if rows.insert(name.to_owned(),observed).is_some(){return None;}
        }
        if rows.len()!=self.values.len(){return None;}
        Some(json!(rows))
    }
}

fn identifiers(value:&Value)->Option<BTreeSet<String>>{
    let mut ids=BTreeSet::new();
    for row in value.as_array()?{
        let name=row.as_str()?;
        if !identifier(name)||!ids.insert(name.to_owned()){return None;}
    }
    Some(ids)
}

fn identifier(s:&str)->bool{
    !s.is_empty()&&s.len()<=64&&s.as_bytes()[0].is_ascii_alphabetic()
        &&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')
}
fn length(n:f64)->Option<f64>{(n.is_finite()&&n>0.&&n<=MAX_DIM).then_some(n)}
fn signed_length(n:f64)->Option<f64>{(n.is_finite()&&n.abs()<=MAX_DIM).then_some(n)}
fn bounded(n:f64)->Option<f64>{(n.is_finite()&&n.abs()<=MAX_COORD).then_some(n)}

fn expression(s:&str,values:&BTreeMap<String,Parameter>)->Option<(f64,BTreeSet<String>)>{
    if s.is_empty()||s.len()>MAX_EXPR_BYTES||!s.is_ascii(){return None;}
    let mut p=Parser{s:s.as_bytes(),i:0,values,used:BTreeSet::new()};
    let n=p.sum(0)?;
    p.space();
    if p.i!=p.s.len()||p.used.is_empty()||!n.length{return None;}
    Some((n.value,p.used))
}
// Dimensional checks are only for admission, not CAD evaluation. The original
// source expression, not this checked magnitude, is sent to the backend.
#[derive(Clone,Copy)]
struct Scalar{value:f64,length:bool}
impl Scalar{
    fn new(value:f64,length:bool)->Option<Self>{Some(Self{value:bounded(value)?,length})}
    fn unit(self)->&'static str{if self.length{"mm"}else{""}}
    fn matches(self,value:&Value)->bool{
        value.as_f64().is_some_and(|n|n.is_finite()&&(n-self.value).abs()<=1e-10*self.value.abs().max(1.))
    }
    fn sum(self,rhs:Self,subtract:bool)->Option<Self>{
        if self.length!=rhs.length{return None;}
        Self::new(if subtract{self.value-rhs.value}else{self.value+rhs.value},self.length)
    }
    fn product(self,rhs:Self,divide:bool)->Option<Self>{
        if divide{
            if rhs.length||rhs.value==0.{return None;}
            Self::new(self.value/rhs.value,self.length)
        }else{
            if self.length&&rhs.length{return None;}
            Self::new(self.value*rhs.value,self.length||rhs.length)
        }
    }
}

struct Parser<'a>{s:&'a [u8],i:usize,values:&'a BTreeMap<String,Parameter>,used:BTreeSet<String>}
impl Parser<'_>{
    fn space(&mut self){while self.s.get(self.i)==Some(&b' '){self.i+=1;}}
    fn eat(&mut self,b:u8)->bool{self.space();if self.s.get(self.i)==Some(&b){self.i+=1;true}else{false}}
    fn sum(&mut self,d:usize)->Option<Scalar>{
        let mut n=self.product(d)?;
        loop{
            if self.eat(b'+'){n=n.sum(self.product(d)?,false)?;}
            else if self.eat(b'-'){n=n.sum(self.product(d)?,true)?;}
            else{return Some(n);}
        }
    }
    fn product(&mut self,d:usize)->Option<Scalar>{
        let mut n=self.atom(d)?;
        loop{
            if self.eat(b'*'){n=n.product(self.atom(d)?,false)?;}
            else if self.eat(b'/'){n=n.product(self.atom(d)?,true)?;}
            else{return Some(n);}
        }
    }
    fn atom(&mut self,d:usize)->Option<Scalar>{
        if d>=MAX_DEPTH{return None;}
        if self.eat(b'-'){let n=self.atom(d+1)?;return Scalar::new(-n.value,n.length);}
        if self.eat(b'+'){return self.atom(d+1);}
        if self.eat(b'('){let n=self.sum(d+1)?;return self.eat(b')').then_some(n);}
        self.space();
        let start=self.i;
        let first=*self.s.get(self.i)?;
        if first.is_ascii_alphabetic(){
            self.i+=1;
            while self.s.get(self.i).is_some_and(|b|b.is_ascii_alphanumeric()||*b==b'_'){self.i+=1;}
            let name=std::str::from_utf8(&self.s[start..self.i]).ok()?;
            let scalar=self.values.get(name)?.scalar;
            self.used.insert(name.to_owned());
            return Some(scalar);
        }
        // Decimal, optionally followed by the exact separated mm token.
        // No exponent, implicit multiplication, other unit or function.
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}
        if self.i==start{return None;}
        if self.s.get(self.i)==Some(&b'.'){
            self.i+=1;let fraction=self.i;
            while self.s.get(self.i).is_some_and(u8::is_ascii_digit){self.i+=1;}
            if self.i==fraction{return None;}
        }
        let value=std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()?;
        let end=self.i;
        self.space();
        let length=self.i>end&&self.s[self.i..].starts_with(b"mm");
        if length{
            self.i+=2;
            if self.s.get(self.i).is_some_and(|b|b.is_ascii_alphanumeric()||*b==b'_'){return None;}
        }
        Scalar::new(value,length)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn literal(n:f64)->Parameter{
        Parameter{scalar:Scalar::new(n,true).unwrap(),expression:n.to_string(),uses:BTreeSet::new()}
    }
    fn literal_grant()->Vec<Value>{vec![json!({"name":"identifier","expression":"length","unit":"mm"})]}
    #[test]
    fn exact_bottom_anchor_and_bounded_arithmetic(){
        let values=BTreeMap::from([("height_mm".into(),literal(10.))]);
        let (n,used)=expression("(-(-(height_mm * 0.5)))",&values).unwrap();
        assert_eq!(n,5.);
        assert_eq!(used,BTreeSet::from(["height_mm".into()]));
        for bad in ["height_mm / 0","height_mm ** 2","height_mm * 10000","height_mm; 1",
            "abs(height_mm)","height_mm + unknown_mm","height_mm 2","height_mm + 1e3",
            "height_mm + 1mm","height_mm + (2","height_mm + 2)","height_mm + .5",
            "height_mm\n+ 1","height_mm + NaN","height_mm + 2."]{
            assert!(expression(bad,&values).is_none(),"{bad}");
        }
        assert!(expression(&format!("{}height_mm{}","(".repeat(20),")".repeat(20)),&values).is_none());
        assert!(expression(&format!("height_mm{}"," ".repeat(128)),&values).is_none());
    }
    #[test]
    fn dimensional_catalog_expressions_admit_only_bounded_lengths(){
        let values=BTreeMap::from([("size_mm".into(),literal(50.))]);
        for (expr,expected) in [("(size_mm / 1.5)",50./1.5),("((size_mm / 3) * 2)",100./3.),
            ("(0 mm - (size_mm) * 0.5)",-25.),("size_mm + 2 mm",52.)]{
            let (n,refs)=expression(expr,&values).unwrap();
            assert!((n-expected).abs()<1e-8);
            assert_eq!(refs,BTreeSet::from(["size_mm".into()]));
        }
        for bad in ["size_mm + 2","size_mm * size_mm","size_mm / size_mm","1 / size_mm",
            "size_mm / 0.00001","size_mm + 1 cm","size_mm + 1 mmx","size_mm / -0",
            "size_mm // 2","size_mm + 1 mm 2"]{
            assert!(expression(bad,&values).is_none(),"{bad}");
        }
    }

    #[test]
    fn declaration_scope_is_literal_positive_mm_only(){
        let p=Parameters::default();
        for bad in [
            json!({"name":"height_mm","unit":"deg","expression":10}),
            json!({"name":"height_mm","unit":"mm","expression":"10"}),
            json!({"name":"height_mm","unit":"mm","expression":0}),
            json!({"name":"height_mm","unit":"mm","expression":1001}),
            json!({"name":"height","unit":"mm","expression":10}),
            json!({"name":"1height_mm","unit":"mm","expression":10}),
            json!({"name":"height_mm","unit":"mm","expression":10,"comment":"extra"}),
        ]{
            assert!(p.declaration(bad.as_object().unwrap(),&literal_grant()).is_none(),"{bad}");
        }
    }
    #[test]
    fn signed_offsets_are_coordinates_not_positive_dimensions(){
        let mut p=Parameters::default();
        let args=json!({"name":"offset_mm","expression":-10,"unit":"mm"});
        assert!(p.declaration(args.as_object().unwrap(),&literal_grant()).is_none());
        let grant=vec![json!({"name":"identifier","expression":"signed_length","unit":"mm"})];
        let d=p.declaration(args.as_object().unwrap(),&grant).unwrap();
        p.confirm(d,&json!({"name":"offset_mm","unit":"mm","value":-10,"display_value":-10})).unwrap();
        let mut refs=BTreeSet::new();
        assert!(p.length_expr(&json!("offset_mm"),&mut refs).is_none());
        assert!(p.length_ref(&json!("offset_mm"),&mut refs).is_none());
        p.coordinate_expr(&json!(["offset_mm",0]),2,&mut refs).unwrap();
        assert_eq!(refs,BTreeSet::from(["offset_mm".into()]));
        assert!(p.coordinate_expr(&json!(["offset_mm",0,0]),2,&mut refs).is_none());
        assert!(p.coordinate_expr(&json!(["unknown_mm",0]),2,&mut refs).is_none());
    }
    #[test]
    fn only_confirmed_lengths_and_actual_rows(){
        let mut p=Parameters::default();
        let args=json!({"name":"height_mm","expression":10.,"unit":"mm"});
        let declare=|p:&Parameters|p.declaration(args.as_object().unwrap(),&literal_grant()).unwrap();
        assert!(p.length_ref(&json!("height_mm"),&mut BTreeSet::new()).is_none());
        let d=declare(&p);
        assert!(p.confirm(d,&json!({"name":"height_mm","unit":"mm","value":11.,"display_value":10.})).is_none());
        let d=declare(&p);
        assert!(p.confirm(d,&json!({"name":"height_mm","unit":"mm","value":10.00000000001,"display_value":10.})).is_none());
        let d=declare(&p);
        p.confirm(d,&json!({"name":"height_mm","unit":"mm","value":10.,"display_value":10.})).unwrap();
        assert!(p.declaration(args.as_object().unwrap(),&literal_grant()).is_none());
        let mut refs=BTreeSet::new();
        p.length_ref(&json!("height_mm"),&mut refs).unwrap();
        p.point_expr(&json!([0,0,"(-(-(height_mm * 0.5)))"]),&mut refs).unwrap();
        p.record_references(refs);
        let mut table=json!({"parameters":[{"source":"user","name":"height_mm","unit":"mm","value":10.,
            "display_value":10.,"error":null,"expression":"10","uses":[],"used_by":["d3"]}]});
        assert!(p.snapshot(&table).is_some());
        table["parameters"][0]["used_by"]=json!([]);
        assert!(p.snapshot(&table).is_none());
    }
}
