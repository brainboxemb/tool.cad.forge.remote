//! Direct Rust consumer: the single ABI 4 product guest and actual CAD stages.
mod named;
mod catalog;
mod project;
mod historical;
mod native_parity;
use forge_cad_remote::wasm_execution::load_runtime;
use serde_json::{Value,json};
use std::{fs,path::Path,time::Instant};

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
        assert_eq!(args.len(),5,"--unified-private unified module CLI evidence path shared parity input");
        let result=std::thread::Builder::new().stack_size(32*1024*1024).spawn(move||{
            let module=Path::new(&args[1]);
            let cli=Path::new(&args[2]);
            let mut report=json!({"result":"failed","scope":"unified ABI4 private CAD; no desktop publication","cases":[]});
            let result=qualify_private(module,cli,Path::new(&args[4]),&mut report);
            if let Err(error)=&result{report["error"]=json!(error);}else{report["result"]=json!("passed");}
            fs::write(Path::new(&args[3]),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
            result
        }).unwrap().join().unwrap();
        if let Err(error)=result{eprintln!("{error}");std::process::exit(1);}
        return;
    }
    panic!("Expected --unified-private or --publication");
}

fn qualify_private(module:&Path,cli:&Path,parity_input:&Path,report:&mut Value)->Result<(),String>{
    let bytes=fs::read(module).map_err(string)?;
    let identity=product_identity(module)?;
    let mut wrong=identity.clone();wrong["sha256"]=json!("0".repeat(64));
    if load_runtime(&bytes,&wrong).is_ok(){return Err("Wrong execution guest hash accepted".into());}
    let mut wrong=identity.clone();wrong["abi"]=json!(999);
    if load_runtime(&bytes,&wrong).is_ok(){return Err("Wrong execution ABI accepted".into());}
    let started=Instant::now();
    let mut runtime=load_runtime(&bytes,&identity)?;
    let seconds=started.elapsed().as_secs_f64();
    report["runtime_setup_seconds"]=json!({"product":seconds});
    println!("Private product Runtime setup: {seconds:.3}s");
    // Match the application: one compiled product host, fresh stores and private
    // stages for each case. Only the deliberately different quota fixture has
    // a separate Runtime configuration.
    historical::qualify(&mut runtime,&bytes,&identity,cli,report)?;
    println!("Unified product CAD group starting: named and consumer admission");
    named::qualify(&mut runtime,cli,report)?;
    println!("Private CAD group starting: generic Runtime");
    named::qualify_generic(&mut runtime,cli,report)?;
    println!("Private CAD group starting: authored catalog");
    catalog::qualify(&mut runtime,cli,report)?;
    println!("Private CAD group starting: project imports");
    project::qualify(&mut runtime,cli,report)?;
    native_parity::qualify(&mut runtime,cli,parity_input,report)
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
