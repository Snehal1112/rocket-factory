//! The built React frontend, embedded into the binary by `build.rs`.

use crate::server::Reply;

/// Rows of path (relative to `dist/`), content type and bytes.
pub type Table = &'static [(&'static str, &'static str, &'static [u8])];

include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));

/// True when the binary was built with a frontend inside.
pub fn is_embedded() -> bool {
    !ASSETS.is_empty()
}

/// The file for a request path in `table`, or `None` for a 404.
/// The lookup is an exact match, so no request path reaches the file system.
pub fn lookup_in(table: Table, path: &str) -> Option<Reply> {
    let path = path.split('?').next().unwrap_or("/");
    let key = match path {
        "/" | "/index.html" => "index.html",
        _ => path.strip_prefix('/')?,
    };
    table
        .iter()
        .find(|(name, _, _)| *name == key)
        .map(|(_, content_type, body)| Reply {
            status: 200,
            content_type,
            body: body.to_vec(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    static FAKE: Table = &[
        ("index.html", "text/html; charset=utf-8", b"<html>"),
        ("assets/app.js", "text/javascript; charset=utf-8", b"js"),
    ];

    #[test]
    fn an_odd_path_is_404() {
        for path in ["/../x", "//x", "/%2e%2e/x", "/assets/../index.html"] {
            assert!(lookup_in(FAKE, path).is_none(), "{path}");
        }
    }

    #[test]
    fn the_built_files_have_their_content_types() {
        let expected = [
            (".html", "text/html; charset=utf-8"),
            (".js", "text/javascript; charset=utf-8"),
            (".css", "text/css; charset=utf-8"),
        ];
        for (name, content_type, _) in ASSETS {
            for (extension, want) in expected {
                if name.ends_with(extension) {
                    assert_eq!(*content_type, want, "{name}");
                }
            }
        }
    }

    #[test]
    fn an_unknown_path_is_404() {
        assert!(lookup_in(FAKE, "/nope.js").is_none());
        assert!(lookup_in(&[], "/").is_none());
    }

    #[test]
    fn the_query_is_ignored() {
        let reply = lookup_in(FAKE, "/assets/app.js?v=1").expect("asset found");
        assert_eq!(reply.status, 200);
        assert_eq!(reply.content_type, "text/javascript; charset=utf-8");
        assert_eq!(reply.body, b"js");
    }

    #[test]
    fn the_root_and_index_give_the_index_page() {
        for path in ["/", "/index.html", "/?x=1"] {
            let reply = lookup_in(FAKE, path).expect("index found");
            assert_eq!(reply.body, b"<html>", "{path}");
        }
    }
}
