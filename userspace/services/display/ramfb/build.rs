fn main() {
    ridl::generate_client("../../../idls/nameserver.ridl", "nameserver.rs").unwrap();
    ridl::generate_server("../../../idls/display.ridl", "display.rs").unwrap();
}
