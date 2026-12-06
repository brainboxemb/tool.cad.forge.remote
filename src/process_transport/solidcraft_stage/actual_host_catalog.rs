//! Independent actual native catalog fixture. No guest or publication authority.
use super::*;

const COMMANDS:&str=include_str!("../../../tests/fixtures/catalog/simple-box/solidcraft.json");

#[test]
#[ignore="requires checksum-qualified actual SolidCraft; run staging-host-adapter profile"]
fn simple_box_bottom_anchor_recomputes(){
    let cli=std::path::PathBuf::from(std::env::var_os("FORGE_TEST_SOLIDCRAFT_CLI").expect("runner supplies CLI"));
    assert!(cli.is_absolute()&&cli.is_file());
    let workspace=tempfile::tempdir().unwrap();
    let root=crate::cad_publication::canonical_workspace(workspace.path()).unwrap();
    let path=root.join("catalog-simple-box.sc");
    let deadline=Instant::now()+RUN;
    let before=BoxInput{dimensions:[40.,30.,10.],corner:[-20.,-15.,0.],name:"Box".into()};
    let after=BoxInput{dimensions:[40.,30.,15.],corner:[-20.,-15.,0.],name:"Box".into()};
    let fixture:Value=serde_json::from_str(COMMANDS).unwrap();
    assert_eq!(fixture["format"],"forge-dev-observed-native-commands");
    assert_eq!(fixture["replayable"],false);
    let commands=fixture["commands"].as_array().unwrap();
    assert_eq!(commands.len(),4);
    let expected=[("length_mm",40.),("width_mm",30.),("height_mm",10.)];
    // This is a fixed trusted construction fixture, not a generic trace replay.
    let mut stage=Session::start_bounded(&cli,&root,None,deadline,12,28,32*1024).unwrap();
    for (row,(name,value)) in commands[..3].iter().zip(expected){
        assert_eq!(row["command"],"parameters.add");
        assert_eq!(row["params"],json!({"name":name,"expression":value,"unit":"mm"}));
        let ack=stage.tool("execute",row.clone(),Budget::Callback,deadline).unwrap();
        assert_eq!(ack["name"],name);
        assert_eq!(ack["unit"],"mm");
        assert_eq!(ack["value"].as_f64(),Some(value));
        assert_eq!(ack["display_value"].as_f64(),Some(value));
    }
    assert_eq!(commands[3]["command"],"solid.box");
    assert_eq!(commands[3]["params"],json!({"length":"length_mm","width":"width_mm",
        "height":"height_mm","operation":"new","center":[0.,0.,"(-(-(height_mm * 0.5)))"],"body_name":"Box"}));
    let created=stage.tool("execute",commands[3].clone(),Budget::Callback,deadline).unwrap();
    assert_eq!(created["created_bodies"],json!(["Box"]));
    assert_eq!(created["changed_bodies"],json!([]));
    assert_eq!(created["removed_bodies"],json!([]));
    assert_eq!(created["bodies"],json!(["Box"]));
    let first=stage.measure(&before,deadline).unwrap();
    stage.save(&path,deadline).unwrap();
    let staged=stage.finish().unwrap();
    let saved=read_saved(&path).unwrap();
    let mut reopen=Session::start_bounded(&cli,&root,Some(&path),deadline,12,28,32*1024).unwrap();
    let initial=parameter_rows(&mut reopen,deadline,expected);
    assert_eq!(reopen.measure(&before,deadline).unwrap(),first);
    let change=reopen.tool("execute",json!({"command":"parameters.change","params":{
        "changes":{"height_mm":"15"}}}),Budget::HostOnly,deadline).unwrap();
    assert_eq!(change["errors"],json!([]));
    let updated=parameter_rows(&mut reopen,deadline,[("length_mm",40.),("width_mm",30.),("height_mm",15.)]);
    for (name,_) in expected{
        assert_eq!(initial[name]["used_by"],updated[name]["used_by"]);
        if name!="height_mm"{assert_eq!(initial[name],updated[name]);}
    }
    let recomputed=reopen.measure(&after,deadline).unwrap();
    let reopened=reopen.finish().unwrap();
    assert_eq!(read_saved(&path).unwrap(),saved);
    assert!(!super::super::QUARANTINED.load(std::sync::atomic::Ordering::Acquire));
    let evidence=json!({"result":"passed","scope":"trusted native catalog construction fixture, no Runtime or publication",
        "source_blob":"f618dd0fcea6953d8e88ff39b845093abe497726",
        "commands_blob":"35893c5e6f178a75a2c476a9f0c62ef845707172",
        "stage":staged,"reopen":reopened,"parameters_before":initial,"parameters_after":updated,
        "geometry_before":first,"geometry_after":recomputed,"saved_file_unchanged":true,"published":false});
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/staging-catalog-simple-box.json",evidence.to_string()).unwrap();
    println!("{evidence}");
}

fn parameter_rows(session:&mut Session,deadline:Instant,expected:[(&str,f64);3])->std::collections::BTreeMap<String,Value>{
    let table=session.tool("execute",json!({"command":"parameters.list","params":{"filter":"all"}}),Budget::HostOnly,deadline).unwrap();
    let mut rows=std::collections::BTreeMap::new();
    for row in table["parameters"].as_array().unwrap().iter().filter(|r|r["source"]=="user"){
        let name=row["name"].as_str().unwrap();
        let value=expected.iter().find(|(n,_)|*n==name).unwrap().1;
        assert_eq!(row["unit"],"mm");
        assert_eq!(row["error"],Value::Null);
        assert_eq!(row["display_value"].as_f64(),Some(value));
        assert_eq!(row["value"].as_f64(),Some(value));
        assert_eq!(row["expression"].as_str().and_then(|s|s.parse::<f64>().ok()),Some(value));
        assert!(row["used_by"].as_array().is_some_and(|r|!r.is_empty()));
        assert!(rows.insert(name.to_owned(),row.clone()).is_none());
    }
    assert_eq!(rows.len(),expected.len());
    rows
}

fn parameter_contract()->(Value,std::collections::BTreeMap<String,Value>){
    let mut contract:Value=serde_json::from_str(include_str!("../../wasm_contract/manifest.json")).unwrap();
    // Qualification-only grant. Application still loads the literal manifest.
    contract["commands"]["parameters.add"]=json!({"effect":"create_parameter",
        "blob":"57fb73276271b4ad2b8a129955b69d163c917780","bytes":5625,
        "variants":[{"name":"identifier","expression":"length","unit":"mm"}]});
    contract["commands"]["solid.box"]["variants"].as_array_mut().unwrap().push(
        json!({"length":"length_ref","width":"length_ref","height":"length_ref","center":"point_expr"}));
    let schemas=[
        ("solid.box",include_str!("../../wasm_contract/solid.box.json")),
        ("solid.sphere",include_str!("../../wasm_contract/solid.sphere.json")),
        ("inspect.measure",include_str!("../../wasm_contract/inspect.measure.json")),
        ("parameters.add",include_str!("../../../tests/fixtures/catalog/simple-box/parameters.add.json")),
    ].into_iter().map(|(name,raw)|{
        let mut records:Vec<Value>=serde_json::from_str(raw).unwrap();
        assert_eq!(records.len(),1);
        assert_eq!(records[0]["id"],name);
        (name.to_owned(),records.remove(0))
    }).collect();
    (contract,schemas)
}

#[test]
#[ignore="requires checksum-qualified actual SolidCraft; run staging-host-adapter profile"]
fn simple_box_consumer_parameter_policy(){
    let cli=std::path::PathBuf::from(std::env::var_os("FORGE_TEST_SOLIDCRAFT_CLI").expect("runner supplies CLI"));
    let (contract,schemas)=parameter_contract();
    let fixture:Value=serde_json::from_str(COMMANDS).unwrap();
    let commands=fixture["commands"].as_array().unwrap();
    let mut stage=NamedStage::start(&cli,&contract,&schemas).unwrap();
    for row in commands{
        stage.call(row["command"].as_str().unwrap(),&row["params"],CALL).unwrap();
    }
    let raw=stage.call("inspect.measure",&json!({}),CALL).unwrap();
    let expected=BoxInput{dimensions:[40.,30.,10.],corner:[-20.,-15.,0.],name:"Box".into()};
    assert!(verified_box(&raw,&expected).is_some());
    let saved=stage.finish(Instant::now()+RUN,&BTreeSet::from(["Box".to_owned()])).unwrap();
    assert!(verified_box(&saved["geometry"],&expected).is_some());
    assert_eq!(saved["verified_user_parameters"]["height_mm"]["value"],10.);
    assert_eq!(saved["verified_user_parameters"]["height_mm"]["used_by"],json!(["d3"]));
    assert_eq!(saved["saved_file_unchanged"],true);
    assert_eq!(saved["published"],false);
    let mut duplicate=NamedStage::start(&cli,&contract,&schemas).unwrap();
    duplicate.call("parameters.add",&commands[0]["params"],CALL).unwrap();
    assert_eq!(duplicate.call("parameters.add",&commands[0]["params"],CALL),Err(StageFailure::Policy));
    assert_eq!(duplicate.call("parameters.add",&commands[1]["params"],CALL),Err(StageFailure::Policy));
    assert_eq!(duplicate.discard().unwrap()["published"],false);
    let mut unknown=NamedStage::start(&cli,&contract,&schemas).unwrap();
    assert_eq!(unknown.call("solid.box",&commands[3]["params"],CALL),Err(StageFailure::Policy));
    assert_eq!(unknown.discard().unwrap()["published"],false);
    let evidence=json!({"result":"passed","scope":"consumer-owned parameter policy, actual native only",
        "saved":saved,"duplicate_latched":true,"unknown_reference_denied":true});
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/staging-catalog-parameter-policy.json",evidence.to_string()).unwrap();
    println!("{evidence}");
}
