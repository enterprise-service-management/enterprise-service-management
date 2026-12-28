//! Development only: prints a key set and a signed token. The key is public knowledge, so anyone can
//! mint tokens it verifies. Never give its key set to a deployment that holds real data.
//!
//!     cargo run --example dev_token -- keys
//!     cargo run --example dev_token -- token <subject> <tenant> [name=value ...]

use axa_test::paseto::TestKeys;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let keys = TestKeys::new();
    match args.first().map(String::as_str) {
        Some("keys") => println!("{}", keys.key_set()),
        Some("token") if args.len() >= 3 => {
            let mut attrs: std::collections::BTreeMap<&str, Vec<&str>> =
                [("tenant", vec![args[2].as_str()])].into();
            for pair in &args[3..] {
                if let Some((name, value)) = pair.split_once('=') {
                    attrs.entry(name).or_default().push(value);
                }
            }
            let mut token = keys
                .token("authentication-service", "enterprise-service-management")
                .subject(&args[1]);
            for (name, values) in attrs {
                token = token.attr(name, values);
            }
            println!("{}", token.sign());
        }
        _ => {
            eprintln!("usage: dev_token keys | token <subject> <tenant> [name=value ...]");
            std::process::exit(2);
        }
    }
}
