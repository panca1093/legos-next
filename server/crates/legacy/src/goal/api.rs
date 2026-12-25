use super::*;

pub(super) async fn runs(Params(id): Params<String>, _req: Request) -> Result<Response> {
    let mut db = store::connection().await?;
    store::get(&mut db, "issue", &id).await?;
    let items = store::list(&mut db, "run", Some(&id))
        .await?
        .into_iter()
        .map(crate::runs::run_view)
        .collect();
    let head = store::head(&mut db).await?;
    Ok(snapshot(store::items(items), head, None))
}
