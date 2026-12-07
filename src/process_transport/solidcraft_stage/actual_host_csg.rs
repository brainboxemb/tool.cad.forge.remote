//! Independent actual native CSG catalog fixture. No guest or publication.
use super::*;

const COMMANDS:&str=include_str!("../../../tests/fixtures/catalog/csg-cube/solidcraft.json");
const MEASUREMENTS:&str=include_str!("../../../tests/fixtures/catalog/csg-cube/measurements.json");
const PARAMETER_VERIFICATION:&str=include_str!("../../../tests/fixtures/catalog/csg-cube/parameter-verification.json");

fn contract()->(Value,std::collections::BTreeMap<String,Value>){
    let grant:Value=serde_json::from_str(include_str!("../../../tests/fixtures/catalog/csg-cube/manifest.json")).unwrap();
    let schemas=[
        ("solid.box",include_str!("../../wasm_contract/solid.box.json")),
        ("solid.sphere",include_str!("../../wasm_contract/solid.sphere.json")),
        ("inspect.measure",include_str!("../../wasm_contract/inspect.measure.json")),
        ("parameters.add",include_str!("../../../tests/fixtures/catalog/simple-box/parameters.add.json")),
        ("solid.cylinder",include_str!("../../../tests/fixtures/catalog/csg-cube/solid.cylinder.json")),
        ("solid.combine",include_str!("../../../tests/fixtures/catalog/csg-cube/solid.combine.json")),
    ].into_iter().map(|(name,raw)|{
        let mut records:Vec<Value>=serde_json::from_str(raw).unwrap();
        assert_eq!(records.len(),1);assert_eq!(records[0]["id"],name);
        (name.to_owned(),records.remove(0))
    }).collect();
    (grant,schemas)
}

#[test]
#[ignore="requires checksum-qualified actual SolidCraft; run staging-host-adapter profile"]
fn actual_csg_catalog_body_effects(){
    let cli=std::path::PathBuf::from(std::env::var_os("FORGE_TEST_SOLIDCRAFT_CLI").expect("runner supplies CLI"));
    let (grant,schemas)=contract();
    let fixture:Value=serde_json::from_str(COMMANDS).unwrap();
    assert_eq!(fixture["format"],"forge-dev-observed-native-commands");
    assert_eq!(fixture["replayable"],false);
    let commands=fixture["commands"].as_array().unwrap();
    assert_eq!(commands.iter().map(|row|row["command"].as_str().unwrap()).collect::<Vec<_>>(),
        ["parameters.add","solid.sphere","solid.box","solid.cylinder","solid.cylinder","solid.cylinder","solid.combine"]);
    let reference:Value=serde_json::from_str(MEASUREMENTS).unwrap();
    let edits:Value=serde_json::from_str(PARAMETER_VERIFICATION).unwrap();
    assert_eq!(edits["before_geometry"],reference);
    let mut cases=Vec::new();
    for (size,expected) in [(50.,&reference[0]),(60.,&edits["edits"][0]["after_geometry"][0])]{
        let mut stage=NamedStage::start(&cli,&grant,&schemas).unwrap();
        let mut replies=Vec::new();
        // Fixed trusted construction fixture only; not a replay of the session.
        for (i,row) in commands.iter().enumerate(){
            let mut params=row["params"].clone();
            if i==0{params["expression"]=json!(size);}
            let reply=stage.call(row["command"].as_str().unwrap(),&params,CALL).unwrap();
            let inventory=match i{0=>None,1|2|6=>Some(json!(["CsgCube"])),_=>Some(json!(["CsgCube","Cylinder3"]))};
            if let Some(inventory)=inventory{assert_eq!(reply["bodies"],inventory);}
            replies.push(reply);
        }
        let measured=stage.call("inspect.measure",&json!({}),CALL).unwrap();
        geometry(&measured,expected);
        let evidence=stage.finish(Instant::now()+RUN,&BTreeSet::from(["CsgCube".to_owned()])).unwrap();
        geometry(&evidence["geometry"],expected);
        let params=evidence["verified_user_parameters"].as_object().unwrap();
        assert_eq!(params.len(),1);assert_eq!(params["size_mm"]["value"],size);
        assert_eq!(params["size_mm"]["used_by"].as_array().unwrap().len(),10);
        assert_eq!(evidence["saved_file_unchanged"],true);
        assert_eq!(evidence["published"],false);
        cases.push(json!({"size_mm":size,"replies":replies,"native":evidence}));
    }
    let mut denied=NamedStage::start(&cli,&grant,&schemas).unwrap();
    denied.call("parameters.add",&commands[0]["params"],CALL).unwrap();
    denied.call("solid.sphere",&commands[1]["params"],CALL).unwrap();
    let mut wrong=commands[2]["params"].clone();wrong["targets"]=json!(["Foreign"]);
    assert_eq!(denied.call("solid.box",&wrong,CALL),Err(StageFailure::Policy));
    assert_eq!(denied.call("solid.box",&commands[2]["params"],CALL),Err(StageFailure::Policy));
    let discarded=denied.discard().unwrap();
    assert_eq!(discarded["saved"],false);assert_eq!(discarded["published"],false);
    let evidence=json!({"result":"passed","scope":"actual native catalog body-effect policy, no guest or publication",
        "cases":cases,"foreign_target_denied_and_latched":true,"discard":discarded});
    std::fs::create_dir_all("build").unwrap();
    std::fs::write("build/staging-catalog-csg-cube.json",evidence.to_string()).unwrap();
    println!("{evidence}");
}
fn geometry(actual:&Value,expected:&Value){
    assert_eq!(actual["body_count"],1);
    let body=&actual["bodies"][0];
    assert_eq!(body["name"],expected["name"]);assert_eq!(body["closed"],true);
    let close=|a:&Value,b:&Value,tolerance:f64|(a.as_f64().unwrap()-b.as_f64().unwrap()).abs()<=tolerance;
    assert!(close(&body["volume_mm3"],&expected["volume_mm3"],0.01));
    for (actual_key,expected_key) in [("min","minimum"),("max","maximum")]{
        let aa=body["bbox"][actual_key].as_array().unwrap();
        let bb=expected[expected_key].as_array().unwrap();
        assert_eq!(aa.len(),3);assert_eq!(bb.len(),3);
        assert!(aa.iter().zip(bb).all(|(a,b)|close(a,b,1e-5)));
    }
}
