//! The small Eng Academi of these tests as a program of its own. packaging/ tries the installed packages against it.
#![cfg(feature = "development-api")]
mod support;
use std::io::Read;

#[test]
#[ignore = "Serves until its input ends. packaging/steps.sh starts it."]
fn serve() {
    let service = support::service::Service::start();
    println!("\nservice {}", service.address);
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
}
