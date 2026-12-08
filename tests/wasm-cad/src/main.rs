//! Direct Rust consumer: the single ABI 4 product guest and actual CAD stages.
mod named;
mod catalog;
mod project;
mod historical;
use serde_json::{Value,json};
use std::{fs,path::Path};

fn main(){
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    if args.first().and_then(|v|v.to_str())==Some("--publication"){
        assert_eq!(args.len(),5,"--publication dynamic module CLI port evidence path");
        let result=std::thread::Builder::new().stack_size(32*1024*1024).spawn(move||{
            let mut report=json!({"result":"failed","scope":"experimental owner-authorized named WASM desktop publication","cases":[]});
            let result=(||->Result<(),String>{
                let port=args[3].to_str().ok_or("Non-UTF-8 port")?.parse::<u16>().map_err(string)?;
                let host=named::load(Path::new(&args[1]))?;
                named::qualify_publication(host,Path::new(&args[2]),port,&mut report)
            })();
            if let Err(error)=&result{report["error"]=json!(error);}else{report["result"]=json!("passed");}
            fs::write(Path::new(&args[4]),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
            result
        }).unwrap().join().unwrap();
        if let Err(error)=result{eprintln!("{error}");std::process::exit(1);}
        return;
    }
    if args.first().and_then(|v|v.to_str())==Some("--unified-private"){
        assert_eq!(args.len(),4,"--unified-private unified module CLI evidence path");
        let result=std::thread::Builder::new().stack_size(32*1024*1024).spawn(move||{
            let module=Path::new(&args[1]);
            let cli=Path::new(&args[2]);
            let mut report=json!({"result":"failed","scope":"unified ABI4 private CAD; no desktop publication","cases":[]});
            let result=historical::qualify(module,cli,&mut report)
                .and_then(|_|qualify_product(module,cli,&mut report));
            if let Err(error)=&result{report["error"]=json!(error);}else{report["result"]=json!("passed");}
            fs::write(Path::new(&args[3]),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
            result
        }).unwrap().join().unwrap();
        if let Err(error)=result{eprintln!("{error}");std::process::exit(1);}
        return;
    }
    panic!("Expected --unified-private or --publication");
}

fn qualify_product(module:&Path,cli:&Path,report:&mut Value)->Result<(),String>{
    println!("Unified product CAD group starting: named and consumer admission");
    named::qualify(&mut named::load(module)?,cli,report)?;
    println!("Private CAD group starting: generic Runtime");
    named::qualify_generic(module,cli,report)?;
    println!("Private CAD group starting: authored catalog");
    catalog::qualify(module,cli,report)?;
    println!("Private CAD group starting: project imports");
    project::qualify(module,cli,report)

}

fn product_identity(module:&Path)->Result<Value,String>{
    if module.file_name().and_then(|name|name.to_str())!=Some("forge_unified.wasm"){
        return Err("Product qualification requires exact unified guest".into());
    }
    let manifest:Value=serde_json::from_slice(&fs::read(module.with_file_name("unified-guest.json")).map_err(string)?).map_err(string)?;
    if manifest["schema"]!=1||manifest["guest"]!="forge_unified.wasm"
        ||manifest["identity"]["abi"]!=forge_wasmtime_probe::UNIFIED_ABI{
        return Err("Invalid product guest identity".into());
    }
    Ok(manifest["identity"].clone())
}

fn string(e:impl std::fmt::Display)->String{e.to_string()}
fn debug(e:impl std::fmt::Debug)->String{format!("{e:?}")}
