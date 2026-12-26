use chrono::{DateTime, Utc};
use shared::vnas::api::ALL_ARTCCS_ENDPOINT;
use shared::vnas::api::minimal::ArtccRoot as MinimalArtccRoot;
use shared::vnas::api::{ArtccRoot, Facility};
use shared::vnas::datafeed::{DatafeedRoot, VnasEnvironment, datafeed_url};

#[tokio::test]
async fn verify_api_dtos() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = reqwest::get(ALL_ARTCCS_ENDPOINT)
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    // The updater tolerates additions, but this contract test should flag them.
    let mut de = serde_json::Deserializer::from_slice(&bytes);
    let roots: Vec<ArtccRoot> =
        serde_ignored::deserialize(&mut de, |path| panic!("unmodeled ARTCC field at {path}"))?;
    de.end()?;
    assert_eq!(roots.len(), 24);
    for root in &roots {
        verify_stars_references(root, &root.facility);
    }
    Ok(())
}

fn verify_stars_references(root: &ArtccRoot, facility: &Facility) {
    for position in &facility.positions {
        if let Some(config) = &position.stars_configuration
            && config.tcp_id.as_ref().is_some_and(|id| !id.is_empty())
        {
            assert!(
                root.stars_assignment(config).is_some(),
                "unresolved STARS TCP for {} in {}",
                position.id,
                root.id
            );
        }
    }
    for child in &facility.child_facilities {
        verify_stars_references(root, child);
    }
}

#[tokio::test]
async fn verify_minimal_api_dtos() -> Result<(), reqwest::Error> {
    let res = reqwest::get(ALL_ARTCCS_ENDPOINT)
        .await?
        .json::<Vec<MinimalArtccRoot>>()
        .await?;
    assert_eq!(res.len(), 24);
    Ok(())
}

#[tokio::test]
async fn verify_datafeed_dtos() -> Result<(), reqwest::Error> {
    let url = datafeed_url(VnasEnvironment::Live);
    let res = reqwest::get(url).await?.json::<DatafeedRoot>().await?;
    assert!(res.updated_at > DateTime::<Utc>::MIN_UTC);
    Ok(())
}
