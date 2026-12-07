//! Direct library adapter. No subprocess, IPC, or native Python fallback.
use super::{packaged_identity,check_identity,decode,unavailable};
use crate::validation::{Mode,Outcome,ValidationInput,ValidationService};
use forge_wasm_host::{SourceValidator,ValidationMode,validate_source,validate_project};
use serde_json::Value;

// The build controller verifies the exact immutable runtime/Forge identity
// and guest hash before providing this trusted build input.
const GUEST:&[u8]=include_bytes!(env!("FORGE_REMOTE_VALIDATION_GUEST"));

pub(super) fn spawn()->Result<ValidationService,String>{
    let identity=packaged_identity().ok_or("Linked validation guest is not packaged")?;
    let raw=option_env!("FORGE_REMOTE_BUILD_IDENTITY").ok_or("Untracked Remote build")?;
    let build:Value=serde_json::from_str(raw).map_err(|_|"Invalid Remote build identity")?;
    check_identity(&identity,&build)?;
    let mut client=Client::default();
    // Expensive engine compilation is lazy on the scheduler thread, never
    // on the document/UI owner thread. Guest instances remain fresh per call.
    ValidationService::spawn_with_project(move|mode,input|client.validate_input(mode,input))
}

#[derive(Default)]
struct Client{
    validator:Option<SourceValidator>,
    failed:bool,
}

impl Client{
    fn validate_input(&mut self,mode:Mode,input:&ValidationInput)->Outcome{
        match input{
            ValidationInput::Source(source)=>self.validate(mode,source),
            ValidationInput::Project(input)=>{
                let prepared=match input.prepare(){
                    Ok(project)=>project,
                    Err(message)=>return Outcome::Unavailable(message),
                };
                self.evaluate(mode,|validator,mode|validate_project(validator,mode,&prepared.source))
            }
        }
    }

    fn validate(&mut self,mode:Mode,source:&str)->Outcome{
        if source.is_empty()||source.len()>64*1024{return unavailable("Invalid validation source size");}
        self.evaluate(mode,|validator,mode|validate_source(validator,mode,source))
    }

    fn evaluate(&mut self,mode:Mode,run:impl FnOnce(&mut SourceValidator,ValidationMode)->Value)->Outcome{
        if self.failed{return unavailable("Linked validation unavailable");}
        if self.validator.is_none(){
            match SourceValidator::from_trusted_wasm(GUEST){
                Ok(validator) if validator.supports_project_source()=>self.validator=Some(validator),
                Ok(_)=>{self.failed=true;return unavailable("Linked validation guest lacks project source support");}
                Err(_)=>{self.failed=true;return unavailable("Linked validation unavailable");}
            }
        }
        let validator=self.validator.as_mut().expect("initialized validator");
        let runtime_mode=match mode{Mode::Syntax=>ValidationMode::Syntax,Mode::Model=>ValidationMode::Model};
        match decode(&run(validator,runtime_mode),mode){
            Ok(outcome)=>outcome,
            Err(_)=>{
                self.validator.take();
                self.failed=true;
                unavailable("Linked validation result rejected")
            }
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn actual_linked_guest_retains_serial_validation_cases(){
        let mut client=Client::default();
        let root=tempfile::tempdir().unwrap();
        let marker=root.path().join("unexpected.txt");
        let write=format!("open({}, 'w').write('unexpected')",serde_json::to_string(&marker.to_string_lossy()).unwrap());
        let good="from cbpf import Box\nmodel = Box(1,2,3)\n";
        let loop_source=format!("{good}while True:\n    pass\n");
        let oversized="x".repeat(65537);
        let rows=[
            (Mode::Syntax,good,"syntax_valid"),
            (Mode::Syntax,"label = 'é'; model = Box(\n","syntax_invalid"),
            (Mode::Syntax,"while True:\n    pass\n","syntax_valid"),
            (Mode::Syntax,write.as_str(),"syntax_valid"),
            (Mode::Model,good,"model_valid"),
            (Mode::Model,"from cbpf import MissingSymbol\n","model_invalid"),
            (Mode::Model,"import cbpf\nmodel = cbpf.box(80,40,5)\n","model_invalid"),
            (Mode::Model,"from cbpf import Box\nmodel = Box(0,2,3)\n","model_invalid"),
            (Mode::Model,loop_source.as_str(),"model_unavailable"),
            (Mode::Model,good,"model_valid"),
            (Mode::Syntax,oversized.as_str(),"unavailable"),
        ];
        for (index,(mode,source,expected)) in rows.into_iter().enumerate(){
            let outcome=client.validate(mode,source);
            let observed=match &outcome{
                Outcome::SyntaxValid=>"syntax_valid",
                Outcome::SyntaxInvalid(_)=>"syntax_invalid",
                Outcome::ModelValid=>"model_valid",
                Outcome::ModelInvalid(_)=>"model_invalid",
                Outcome::ModelUnavailable(_)=>"model_unavailable",
                Outcome::Unavailable(_)=>"unavailable",
            };
            assert_eq!(observed,expected,"case {index}: {outcome:?}");
            if index==1{
                let Outcome::SyntaxInvalid(rows)=&outcome else{unreachable!()};
                assert_eq!(rows.len(),1);
                assert_eq!(rows[0].line,Some(1));
                assert!(rows[0].column.is_some());
            }
            if index==5{
                let Outcome::ModelInvalid(rows)=&outcome else{unreachable!()};
                assert_eq!(rows.len(),1);
                assert_eq!(rows[0].code,"API_SYMBOL_UNAVAILABLE");
                assert_eq!(rows[0].line,Some(1));
            }
        }
        assert!(!marker.exists());
        assert!(!client.failed);
        println!("Linked validation passed 11 serial source cases, including recovery and no syntax effects");
    }

    #[test]
    fn actual_linked_guest_retains_project_validation_cases(){
        use forge_wasm_host::project_source::{ProjectModule,ProjectSource};
        let root=tempfile::tempdir().unwrap();
        let marker=root.path().join("unexpected.txt");
        let write=format!("open({}, 'w').write('unexpected')",serde_json::to_string(&marker.to_string_lossy()).unwrap());
        let entry="from Helper import make\nmodel = make()\n";
        let helper="from cbpf import Box\ndef make(): return Box(1,2,3)\n";
        let bad_helper=helper.replace("Box(1,","Box(0,");
        let project=|source:&str,helper:Option<&str>|ProjectSource::new("entry.py".into(),source.into(),
            helper.into_iter().map(|source|ProjectModule::Module{name:"Helper".into(),source:source.into()}).collect()).unwrap();
        let valid=project(entry,Some(helper));
        let mut client=Client::default();
        let evaluate=|client:&mut Client,mode,project:&ProjectSource|
            client.evaluate(mode,|validator,mode|validate_project(validator,mode,project));
        assert_eq!(evaluate(&mut client,Mode::Syntax,&project(&write,Some(&write))),Outcome::SyntaxValid);
        assert_eq!(evaluate(&mut client,Mode::Model,&valid),Outcome::ModelValid);
        let Outcome::SyntaxInvalid(helper_diagnostics)=evaluate(&mut client,Mode::Syntax,&project(entry,Some("def broken(\n"))) else{panic!("Helper syntax accepted")};
        assert_eq!(helper_diagnostics.len(),1);
        assert!(helper_diagnostics[0].message.starts_with("Helper.py: "));
        assert_eq!((helper_diagnostics[0].line,helper_diagnostics[0].column),(None,None));
        let Outcome::SyntaxInvalid(entry_diagnostics)=evaluate(&mut client,Mode::Syntax,&project("def entry_bad(\n",Some(helper))) else{panic!("Entry syntax accepted")};
        assert_eq!(entry_diagnostics.len(),1);
        assert_eq!(entry_diagnostics[0].line,Some(1));
        assert!(entry_diagnostics[0].column.is_some());
        assert!(matches!(evaluate(&mut client,Mode::Model,&project(entry,None)),Outcome::ModelInvalid(_)));
        assert!(matches!(evaluate(&mut client,Mode::Model,&project(entry,Some(&bad_helper))),Outcome::ModelInvalid(_)));
        // No serialized worker request in the linked adapter. Exercise the
        // shared typed manifest's malformed-wire boundary independently.
        let mut malformed=valid.encode();
        malformed.push(b' ');
        assert!(ProjectSource::decode(&malformed).is_err());
        assert_eq!(evaluate(&mut client,Mode::Model,&valid),Outcome::ModelValid);
        assert!(!marker.exists());
        assert!(!client.failed);
        println!("Linked validation passed 8 project cases, including typed manifest denial and recovery");
    }
}
