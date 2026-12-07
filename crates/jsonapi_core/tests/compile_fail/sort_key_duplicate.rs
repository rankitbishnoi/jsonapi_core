use jsonapi_core::SortKey;

#[derive(SortKey)]
enum Bad {
    #[sort(alias = "title")]
    Name,
    Title,
}

fn main() {}
