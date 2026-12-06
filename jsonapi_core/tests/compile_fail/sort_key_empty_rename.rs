use jsonapi_core::SortKey;

#[derive(SortKey)]
enum Bad {
    #[sort(rename = "")]
    A,
}

fn main() {}
