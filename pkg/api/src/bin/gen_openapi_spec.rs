//! Prints the OpenAPI spec, which the web client is made from.

fn main() {
    println!("{}", api::http_server::openapi().to_pretty_json().unwrap());
}
