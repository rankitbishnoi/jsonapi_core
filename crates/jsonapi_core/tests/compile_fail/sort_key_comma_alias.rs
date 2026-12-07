use jsonapi_core::SortKey;

#[derive(SortKey)]
enum Bad {
    #[sort(alias = "a,b")]
    A,
}

fn main() {}
