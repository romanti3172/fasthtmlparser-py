# Changelog

## Unreleased

The features of z3l.FastHtmlParser 1.10.0, from the Rust crate `fasthtmlparser` 1.10.0, with the API of the
pure-Python port `fasthtmlparser-pure` 1.10.0 (code runs on either, only the import differs):

- `Node.attributes()`: every attribute of a tag in source order as `Attribute` objects, as a browser reads them:
  `name` in lower case, `value` decoded, `body` as written, `has_value`; of a repeated name only the first one;
  `name, value = attribute` unpacks one.
- Forms: `Node.form()` (the form a tag is or belongs to, `form="id"` first), `Document.forms()` and `Node.forms()`;
  `Form` (also `Form(node)` for a `<form>` node) has `node`, `action` (absolute), `method`, `enctype`, `controls()`
  and `fields(submitter=None)`: the `(name, value)` pairs a browser sends, ready for `urllib.parse.urlencode` or
  `requests`.
- `Document.markdown()`, `Node.markdown()` and `html_to_markdown(html)`: HTML to Markdown (CommonMark with the GitHub
  tables, strikethrough and task lists); keyword options `links=True`, `images=True`.
- `Document.sanitize()`, `Node.sanitize()` and `sanitize_html(html)`: an allowlist HTML sanitizer; keyword options
  `allowed_tags`, `allowed_attributes`, `url_attributes`, `allowed_schemes`, `allowed_css_properties`,
  `removed_with_content` (sets that replace the defaults, exported as the `SANITIZE_*` frozensets),
  `allow_data_attributes`, `allow_data_images`, `absolute_urls`, `link_rel`.
- `Document.json_ld()` and `json_ld(html, url=None)`: schema.org structured data from the
  `<script type="application/ld+json">` blocks. `StructuredData` (`items`, `errors`, `find`, `find_all`,
  `find_by_id`), `StructuredItem` (`types`, `id`, `source`, `position`, `value` as a dict with `int` / `Decimal`
  numbers, `to_json()`, `is_type()`, `has()`, `get_string`, `get_strings`, `get_decimal` as a `decimal.Decimal`,
  `get_url`, `get_urls`, `get_item`, `get_items`), `StructuredDataError` and the enum `StructuredDataSource`. An item
  is one Python object however it is reached (`find()`, `items`, `get_item()`, a `{"@id"}` reference).
- `Document.article()` and `article(html, url=None)`: the main content of a page by the method of Mozilla's
  Readability. `ReadableArticle` has `title`, `byline`, `excerpt`, `site_name`, `published_time`, `image`,
  `language`, `content` (clean HTML), `text_content`, `markdown` and `length`. `Document.is_probably_readable()` and
  `is_probably_readable(html)` (keyword options `min_content_length=140`, `min_score=20.0`).
- The GIL is released while `markdown()`, `sanitize()`, `json_ld()` and `article()` run.
- `parse()` also takes a `bytearray` or `memoryview`, and a `str` with lone surrogates (each becomes U+FFFD) instead
  of raising `UnicodeEncodeError`.
- `CssQuery` and `XPathQuery` take their target positionally only (`all(target, /)`), as the stubs said.
- `href`, `src` and the other resolved links follow the Rust crate 1.10.0: unusual links are resolved as .NET's
  System.Uri resolves them (a lone `%` becomes `%25`, `href="#"` keeps its empty fragment, a ':' that ends no scheme,
  control chars, IPv6 hosts, ...); ordinary links do not change.
- Checked against z3l.FastHtmlParser (.NET): `tests/test_conformance_features.py` and the feature tests of the
  pure-Python port, with only the import changed, on the data of `testdata/features` (613 pages) and on the 130 test
  pages of Mozilla Readability (CI fetches them). Type stubs for everything.
- Benchmarks of the features: `bench/bench_markdown.py`, `bench_sanitize.py`, `bench_jsonld.py`, `bench_article.py`,
  against the pure-Python port and the usual Python libraries.
