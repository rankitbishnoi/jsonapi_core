use jsonapi_core::SortKey;

#[derive(SortKey)]
enum Bad {
    #[sort(case = "snake_case")]
    Title,
}

fn main() {}
