fn main() {
    ridl::generate_server("../../idls/nameserver.ridl", "nameserver.rs").unwrap();
}
