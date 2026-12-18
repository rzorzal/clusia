//! The reviews the viewer submitted, from GitHub's contributions (read-only).

use clusia_core::time::parse_rfc3339;
use clusia_core::{PrRef, SubmittedReview};
use serde::Deserialize;
use serde_json::json;

use crate::github::{GitHub, MAX_PAGES, ProviderError, decode};

const REVIEW_CONTRIBUTIONS: &str =
    "query ReviewContributions($from: DateTime!, $to: DateTime!, $after: String) {
  viewer {
    contributionsCollection(from: $from, to: $to) {
      pullRequestReviewContributions(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes {
          occurredAt
          pullRequestReview { id url state }
          pullRequest { number repository { nameWithOwner } }
        }
      }
    }
  }
}";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    page_info: PageInfo,
    nodes: Vec<Option<RawContribution>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawContribution {
    occurred_at: String,
    pull_request_review: Option<RawReview>,
    pull_request: Option<RawPull>,
}

#[derive(Deserialize)]
struct RawReview {
    id: String,
    url: String,
    #[serde(default)]
    state: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPull {
    number: u64,
    repository: RawRepo,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRepo {
    name_with_owner: String,
}

fn submitted(raw: RawContribution) -> Option<SubmittedReview> {
    let review = raw.pull_request_review?;
    let pull = raw.pull_request?;
    let (owner, repo) = pull.repository.name_with_owner.split_once('/')?;
    Some(SubmittedReview {
        id: review.id,
        url: review.url,
        pr: PrRef::new(owner, repo, pull.number).ok()?,
        state: review.state,
        submitted_unix: parse_rfc3339(&raw.occurred_at)?,
    })
}

impl GitHub {
    /// The reviews the viewer submitted between `from` and `to` (RFC 3339; GitHub allows at
    /// most a year between them), 100 per page. Contributions GitHub hides from the viewer,
    /// or that cannot be read, are left out.
    pub async fn submitted_reviews(
        &self,
        from: &str,
        to: &str,
    ) -> Result<Vec<SubmittedReview>, ProviderError> {
        let mut out = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let data = self
                .graphql(
                    REVIEW_CONTRIBUTIONS,
                    json!({ "from": from, "to": to, "after": after }),
                )
                .await?;
            let page = data
                .pointer("/viewer/contributionsCollection/pullRequestReviewContributions")
                .filter(|p| !p.is_null())
                .ok_or_else(|| ProviderError::EmptyPayload("the review contributions".into()))?;
            let page: Page = decode(page.clone())?;
            out.extend(page.nodes.into_iter().flatten().filter_map(submitted));
            match page.page_info {
                PageInfo {
                    has_next_page: true,
                    end_cursor: Some(cursor),
                } => after = Some(cursor),
                _ => break,
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{Token, TokenOrigin};
    use serde_json::Value;
    use wiremock::matchers::{body_partial_json, body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn node(n: u64, repo: &str, at: &str) -> Value {
        json!({
            "occurredAt": at,
            "pullRequestReview": {
                "id": format!("PRR_{n}"),
                "url": format!("https://github.com/{repo}/pull/{n}#pullrequestreview-{n}"),
                "state": "APPROVED"
            },
            "pullRequest": { "number": n, "repository": { "nameWithOwner": repo } }
        })
    }

    fn page(nodes: Vec<Value>, next: Option<&str>) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(json!({ "data": { "viewer": {
            "contributionsCollection": { "pullRequestReviewContributions": {
                "pageInfo": { "hasNextPage": next.is_some(), "endCursor": next },
                "nodes": nodes
            } }
        } } }))
    }

    #[tokio::test]
    async fn submitted_reviews_follow_pages_and_skip_what_cannot_be_read() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("pullRequestReviewContributions"))
            .and(body_partial_json(json!({ "variables": {
                "from": "2026-06-01T00:00:00Z", "to": "2026-12-01T00:00:00Z", "after": null
            } })))
            .respond_with(page(
                vec![
                    node(7, "acme/widgets", "2026-11-30T10:00:00Z"),
                    Value::Null,
                    json!({ "occurredAt": "2026-11-29T10:00:00Z", "pullRequestReview": null,
                            "pullRequest": null }),
                ],
                Some("c1"),
            ))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_partial_json(json!({ "variables": { "after": "c1" } })))
            .respond_with(page(
                vec![node(3, "rzorzal/clusia", "2026-10-02T08:30:00Z")],
                None,
            ))
            .expect(1)
            .mount(&server)
            .await;
        let gh = GitHub::new(&server.uri(), Token::new("t", TokenOrigin::Pat)).unwrap();
        let got = gh
            .submitted_reviews("2026-06-01T00:00:00Z", "2026-12-01T00:00:00Z")
            .await
            .unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].pr.to_string(), "acme/widgets#7");
        assert_eq!(got[0].id, "PRR_7");
        assert_eq!(got[0].state, "APPROVED");
        assert_eq!(
            got[0].submitted_unix,
            parse_rfc3339("2026-11-30T10:00:00Z").unwrap()
        );
        assert_eq!(got[1].pr.to_string(), "rzorzal/clusia#3");
    }

    #[tokio::test]
    async fn submitted_reviews_without_a_viewer_is_an_empty_payload() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "data": { "viewer": null } })),
            )
            .mount(&server)
            .await;
        let gh = GitHub::new(&server.uri(), Token::new("t", TokenOrigin::Pat)).unwrap();
        assert!(matches!(
            gh.submitted_reviews("a", "b").await,
            Err(ProviderError::EmptyPayload(_))
        ));
    }
}
