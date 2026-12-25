use std::collections::BTreeSet;

use super::server;

fn without_names(path: &str) -> String {
    path.split('/')
        .map(|part| if part.starts_with('{') { "{}" } else { part })
        .collect::<Vec<_>>()
        .join("/")
}

fn contract() -> BTreeSet<String> {
    let text = include_str!("../../../../../api/openapi.yaml");
    let paths = text.split_once("\npaths:\n").expect("paths").1;
    let mut found = BTreeSet::new();
    let mut path = String::new();
    for line in paths.lines() {
        if !line.starts_with(' ') && !line.trim().is_empty() {
            break;
        }
        if let Some(name) = line.strip_prefix("  /") {
            path = without_names(&format!("/{}", name.trim_end().trim_end_matches(':')));
        } else if let Some((method, _)) = line.strip_prefix("    ").and_then(|l| l.split_once(':'))
            && ["get", "post", "put", "patch", "delete"].contains(&method)
        {
            found.insert(format!("{} {path}", method.to_uppercase()));
        }
    }
    found
}

#[tokio::test]
async fn contract_and_routes_name_the_same_operations() {
    let env = server().await;
    let routes: BTreeSet<String> = env
        .app
        .routes()
        .iter()
        .filter_map(|route| match route.uri.as_str() {
            "/oauth/callback" => Some((route, "/oauth/callback")),
            uri => Some((route, uri.strip_prefix("/api/v1")?)),
        })
        .flat_map(|(route, uri)| {
            let uri = without_names(uri);
            route
                .methods
                .iter()
                .map(move |method| format!("{} {uri}", method.as_str()))
        })
        .filter(|operation| !operation.starts_with("HEAD "))
        .collect();
    let contract = contract();
    assert!(
        contract.len() > 150,
        "only {} operations read",
        contract.len()
    );

    let no_route: Vec<_> = contract.difference(&routes).collect();
    let not_written: Vec<_> = routes.difference(&contract).collect();
    assert!(
        no_route.is_empty() && not_written.is_empty(),
        "in the contract without a route: {no_route:#?}\nroutes missing in the contract: {not_written:#?}"
    );
}
