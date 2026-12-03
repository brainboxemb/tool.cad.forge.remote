//! Owner-side model authoring policy. A grant is scoped to the current model
//! at Connect plus models created by that session; never to a GUI view or disk path.
use crate::{execution::Execution,forge_model::{ModelId,Origin},forge_run::RunId,workspace::Workspace};
use serde_json::{Value,json};
use std::collections::{HashSet,HashMap};

pub(crate) const MAX_MODEL_JSON:usize=60*1024;
const MAX_CREATED:usize=32;
pub(crate) const NAMES:[&str;7]=["model_list","model_create","model_read","model_update","run_list","run_read","run_parameters"];

pub(crate) struct ModelGrant{
    allowed:HashSet<ModelId>,
    created:HashMap<String,ModelId>,
}

impl ModelGrant{
    pub fn new(current:ModelId)->Self{
        Self{allowed:HashSet::from([current]),created:HashMap::new()}
    }

    pub fn catalogue(&self)->Value{
        let id=json!({"type":"string","maxLength":32,"description":"Opaque model ID returned by model_list or model_create"});
        let revision=json!({"type":"integer","minimum":0});
        let source=json!({"type":"string","maxLength":65536,"description":"Complete ForgeScript source; serialized arguments must fit 60 KiB"});
        let spec=|name:&str,description:&str,properties:Value,required:Value|
            json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,
                "required":required,"additionalProperties":false}});
        json!({"tools":[
            spec("model_list","List only models authorized in this session. No file or GUI state.",json!({}),json!([])),
            spec("model_create","Create an unsaved in-memory ForgeScript model. A request_id identifies this creation; repeating it never creates another model. No execution.",
                json!({"name":{"type":"string","maxLength":128},"source":source,"request_id":{"type":"string","maxLength":64}}),json!(["name","source","request_id"])),
            spec("model_read","Read the current source and revision of an authorized model.",json!({"model_id":id}),json!(["model_id"])),
            spec("model_update","Replace source at the expected revision. No save or execution.",json!({"model_id":id,"revision":revision,"source":source}),json!(["model_id","revision","source"])),
            spec("run_list","List retained source runs of an authorized model. Each run is bound to the source revision at submission.",json!({"model_id":id}),json!(["model_id"])),
            spec("run_read","Read one retained run's status, timing, bounded output and diagnostic code. This does not inspect the live CAD document.",json!({"model_id":id,"run_id":{"type":"string","maxLength":32}}),json!(["model_id","run_id"])),
            spec("run_parameters","Read the retained parameter values of one exact source run. Pending or unavailable is explicit; never queries the current CAD document.",json!({"model_id":id,"run_id":{"type":"string","maxLength":32}}),json!(["model_id","run_id"]))
        ]})
    }

    pub fn call(&mut self,name:&str,args:&Value,workspace:&mut Workspace,execution:&Execution,blocked:bool)->Result<Value,String>{
        if args.to_string().len()>MAX_MODEL_JSON{return Err("Model arguments exceed limit".into());}
        match name{
            "model_list"=>{
                keys(args,&[])?;
                Ok(json!({"models":workspace.models().iter().filter(|m|self.allowed.contains(&m.id))
                    .map(|m|m.as_json()).collect::<Vec<_>>()}))
            }
            "model_create"=>{
                keys(args,&["name","source","request_id"])?;
                let name=text(args,"name")?;
                let source=text(args,"source")?;
                let request=text(args,"request_id")?;
                if request.is_empty()||request.len()>64||!request.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'){
                    return Err("Invalid creation request ID".into());
                }
                if let Some(id)=self.created.get(request){
                    // A replay retrieves the original creation, never reapplies its payload.
                    let model=workspace.model(*id).ok_or("Created model is no longer available")?;
                    return Ok(model.summary.as_json());
                }
                if blocked{return Err("Model authoring temporarily unavailable".into());}
                if self.created.len()>=MAX_CREATED{return Err("Session creation limit reached".into());}
                let id=workspace.create_model(name,source,Origin::Assistant)?;
                self.allowed.insert(id);
                self.created.insert(request.to_owned(),id);
                Ok(workspace.model(id).expect("just created").summary.as_json())
            }
            "model_read"=>{
                keys(args,&["model_id"])?;
                let id=self.authorized(args,workspace)?;
                Ok(workspace.model(id).expect("authorized model").as_json())
            }
            "model_update"=>{
                keys(args,&["model_id","revision","source"])?;
                let id=self.authorized(args,workspace)?;
                if blocked{return Err("Model authoring temporarily unavailable".into());}
                let revision=args["revision"].as_u64().ok_or("Invalid revision")?;
                let source=text(args,"source")?;
                Ok(workspace.update_model(id,revision,source,Origin::Assistant)?.summary.as_json())
            }
            "run_list"=>{
                keys(args,&["model_id"])?;
                let id=self.authorized(args,workspace)?;
                Ok(json!({"runs":execution.model_runs(id).map(|r|r.summary_json()).collect::<Vec<_>>()}))
            }
            "run_read"|"run_parameters"=>{
                keys(args,&["model_id","run_id"])?;
                let id=self.authorized(args,workspace)?;
                let run_id=RunId::parse(text(args,"run_id")?)?;
                let run=execution.model_run(run_id).filter(|r|r.model.id==id).ok_or("Run not retained or not authorized")?;
                Ok(if name=="run_parameters"{run.parameters_json()}else{run.as_json()})
            }
            _=>Err("Unknown model tool".into()),
        }
    }

    fn authorized(&self,args:&Value,workspace:&Workspace)->Result<ModelId,String>{
        let id=ModelId::parse(text(args,"model_id")?)?;
        if !self.allowed.contains(&id)||workspace.model(id).is_none(){
            return Err("Model is not authorized or no longer available".into());
        }
        Ok(id)
    }
}

fn keys(args:&Value,expected:&[&str])->Result<(),String>{
    let obj=args.as_object().ok_or("Arguments must be an object")?;
    if obj.len()!=expected.len()||!expected.iter().all(|key|obj.contains_key(*key)){
        return Err("Unexpected model arguments".into());
    }
    Ok(())
}
fn text<'a>(args:&'a Value,key:&str)->Result<&'a str,String>{
    args[key].as_str().filter(|s|!s.contains('\0')).ok_or_else(||"Invalid model argument".into())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn scoped_session_creation_editing_and_replay_are_view_independent(){
        let mut workspace=Workspace::default();
        workspace.set_source("private",0,false).unwrap();
        let private=workspace.active_model().summary.id;
        workspace.new_tab().unwrap();
        workspace.set_source("shared",workspace.revision(),false).unwrap();
        let shared=workspace.active_model();
        let mut grant=ModelGrant::new(shared.summary.id);
        let execution=Execution::default();
        let list=grant.call("model_list",&json!({}),&mut workspace,&execution,false).unwrap();
        assert_eq!(list["models"],json!([shared.summary.as_json()]));
        assert!(grant.call("model_read",&json!({"model_id":private.to_string()}),&mut workspace,&execution,false).is_err());
        let args=json!({"name":"New model","source":"Box(1,2,3)","request_id":"one"});
        let created=grant.call("model_create",&args,&mut workspace,&execution,false).unwrap();
        assert_eq!(created,grant.call("model_create",&args,&mut workspace,&execution,false).unwrap());
        assert_eq!(workspace.models().len(),3);
        workspace.select(private.0).unwrap();
        let update=json!({"model_id":created["model_id"],"revision":created["revision"],"source":"Box(4,5,6)"});
        assert!(grant.call("model_update",&update,&mut workspace,&execution,true).is_err());
        let next=grant.call("model_update",&update,&mut workspace,&execution,false).unwrap();
        assert!(next["revision"].as_u64().unwrap()>created["revision"].as_u64().unwrap());
        assert!(grant.call("model_update",&update,&mut workspace,&execution,false).is_err());
        let read=grant.call("model_read",&json!({"model_id":created["model_id"]}),&mut workspace,&execution,false).unwrap();
        assert_eq!(read["source"],"Box(4,5,6)");
        assert_eq!(workspace.source(),"private");
        let model=workspace.model(ModelId::parse(read["model_id"].as_str().unwrap()).unwrap()).unwrap();
        assert!(!model.can_run());
        assert_eq!(grant.call("run_list",&json!({"model_id":created["model_id"]}),&mut workspace,&execution,false).unwrap(),json!({"runs":[]}));
        assert!(grant.call("run_parameters",&json!({"model_id":created["model_id"],"run_id":"run-1"}),&mut workspace,&execution,false).is_err());
        assert!(grant.call("model_run",&json!({}),&mut workspace,&execution,false).is_err());
        assert!(grant.call("model_update",&json!({"model_id":private.to_string(),"revision":1,"source":"bad"}),&mut workspace,&execution,false).is_err());
    }
}
