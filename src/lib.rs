//! Python bindings of fasthtmlparser (the Rust port of z3l.FastHtmlParser).
//!
//! A Python `Document` holds the parsed page in an `Arc`; a `Node` holds the same `Arc` and the tag index, so nodes
//! stay valid as long as any of them is alive, and no Python object is borrowed while Rust code runs.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, LazyLock, Mutex};

use fasthtmlparser as fh;
use pyo3::create_exception;
use pyo3::exceptions::{PyIndexError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{
    PyBool, PyByteArray, PyBytes, PyDict, PyFloat, PyFrozenSet, PyInt, PyIterator, PyList,
    PyMemoryView, PyString, PyTuple,
};
use pyo3::{PyTraverseError, PyVisit};

create_exception!(
    fasthtmlparser,
    CssSelectorError,
    PyValueError,
    "An invalid CSS selector."
);
create_exception!(
    fasthtmlparser,
    XPathError,
    PyValueError,
    "An invalid XPath expression, or one that cannot be evaluated."
);

// ----- query caches: the string methods compile a query once -----

type Cache<Q> = LazyLock<Mutex<HashMap<String, Arc<Q>>>>;

static CSS_CACHE: Cache<fh::CssQuery> = LazyLock::new(Default::default);
static XPATH_CACHE: Cache<fh::XPathQuery> = LazyLock::new(Default::default);

fn cached<Q, E: std::fmt::Display>(
    cache: &Mutex<HashMap<String, Arc<Q>>>,
    key: &str,
    compile: impl FnOnce(&str) -> Result<Q, E>,
) -> Result<Arc<Q>, String> {
    if let Some(q) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(key) {
        return Ok(q.clone());
    }
    let q = Arc::new(compile(key).map_err(|e| e.to_string())?);
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if c.len() >= 1024 {
        c.clear(); // dynamically built queries must not grow the cache forever
    }
    c.insert(key.to_string(), q.clone());
    Ok(q)
}

fn css(selector: &str) -> PyResult<Arc<fh::CssQuery>> {
    cached(&CSS_CACHE, selector, fh::CssQuery::compile).map_err(CssSelectorError::new_err)
}

fn xpath(expression: &str) -> PyResult<Arc<fh::XPathQuery>> {
    cached(&XPATH_CACHE, expression, fh::XPathQuery::compile).map_err(XPathError::new_err)
}

/// Runs an XPath evaluation; the few expressions that fail at run time (sum() of a string) panic in Rust.
fn evaluate<T>(f: impl FnOnce() -> T) -> PyResult<T> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        let message = e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "the XPath expression cannot be evaluated".into());
        XPathError::new_err(message)
    })
}

fn nodes_of(doc: &Arc<fh::Document>, nodes: Vec<fh::Node<'_>>) -> Vec<Node> {
    nodes
        .into_iter()
        .map(|n| Node {
            doc: doc.clone(),
            index: n.index() as u32,
        })
        .collect()
}

fn node_of(doc: &Arc<fh::Document>, node: Option<fh::Node<'_>>) -> Option<Node> {
    node.map(|n| Node {
        doc: doc.clone(),
        index: n.index() as u32,
    })
}

// ----- search criteria (keyword arguments) -----

/// The criteria of find(), find_all(), matches() and the like, as owned strings a Query can borrow.
struct Criteria {
    name: Option<String>,
    class: Option<String>,
    id: Option<String>,
    attr: Option<(String, String)>,
    text: Option<String>,
    id_starts_with: Option<String>,
    text_starts_with: Option<String>,
    body: Option<String>,
    body_starts_with: Option<String>,
    source: Option<String>,
}

impl Criteria {
    fn query(&self) -> fh::Query<'_> {
        let mut q = match &self.name {
            Some(n) => fh::by_name(n),
            None => fh::any(),
        };
        if let Some(v) = &self.class {
            q = q.class(v);
        }
        if let Some(v) = &self.id {
            q = q.id(v);
        }
        if let Some((n, v)) = &self.attr {
            q = q.attr(n, v);
        }
        if let Some(v) = &self.text {
            q = q.text(v);
        }
        if let Some(v) = &self.id_starts_with {
            q = q.id_starts_with(v);
        }
        if let Some(v) = &self.text_starts_with {
            q = q.text_starts_with(v);
        }
        if let Some(v) = &self.body {
            q = q.body(v);
        }
        if let Some(v) = &self.body_starts_with {
            q = q.body_starts_with(v);
        }
        if let Some(v) = &self.source {
            q = q.source(v);
        }
        q
    }
}

const CRITERIA: &str =
    "class_, id, attr, text, id_starts_with, text_starts_with, body, body_starts_with, source";

/// The search criteria from the name and the keyword arguments; an unknown keyword is a TypeError.
fn criteria(name: Option<String>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<Criteria> {
    let mut c = Criteria {
        name,
        class: None,
        id: None,
        attr: None,
        text: None,
        id_starts_with: None,
        text_starts_with: None,
        body: None,
        body_starts_with: None,
        source: None,
    };
    let Some(kwargs) = kwargs else { return Ok(c) };
    for (key, value) in kwargs.iter() {
        let key: String = key.extract()?;
        if value.is_none() {
            continue;
        }
        if key == "attr" {
            c.attr = Some(
                value
                    .extract()
                    .map_err(|_| PyTypeError::new_err("attr= takes a (name, value) tuple"))?,
            );
            continue;
        }
        let v: String = value
            .extract()
            .map_err(|_| PyTypeError::new_err(format!("{key}= takes a str")))?;
        let slot = match key.as_str() {
            "class_" => &mut c.class,
            "id" => &mut c.id,
            "text" => &mut c.text,
            "id_starts_with" => &mut c.id_starts_with,
            "text_starts_with" => &mut c.text_starts_with,
            "body" => &mut c.body,
            "body_starts_with" => &mut c.body_starts_with,
            "source" => &mut c.source,
            _ => {
                return Err(PyTypeError::new_err(format!(
                    "unexpected keyword argument '{key}' (the criteria are {CRITERIA})"
                )))
            }
        };
        *slot = Some(v);
    }
    Ok(c)
}

// ----- Document -----

/// A parsed HTML or XML page: a flat list of tags in document order.
#[pyclass(frozen, module = "fasthtmlparser")]
struct Document {
    doc: Arc<fh::Document>,
}

/// Parses an HTML or XML page. Bytes are read as UTF-8 (invalid sequences become U+FFFD). With url, relative
/// links (Node.href, Node.src) are resolved against it.
#[pyfunction]
#[pyo3(signature = (html, url = None))]
fn parse(py: Python<'_>, html: &Bound<'_, PyAny>, url: Option<&str>) -> PyResult<Document> {
    let source = source_of(html, "parse")?;
    // the page is parsed without the GIL: other threads run meanwhile
    Ok(Document {
        doc: Arc::new(parse_source(py, source, url)),
    })
}

#[pymethods]
impl Document {
    #[new]
    #[pyo3(signature = (html, url = None))]
    fn new(py: Python<'_>, html: &Bound<'_, PyAny>, url: Option<&str>) -> PyResult<Document> {
        parse(py, html, url)
    }

    /// The page URL given to parse(), or "".
    #[getter]
    fn url(&self) -> &str {
        self.doc.url()
    }

    /// The page source.
    #[getter]
    fn source(&self) -> &str {
        self.doc.source()
    }

    fn __len__(&self) -> usize {
        self.doc.len()
    }

    fn __getitem__(&self, index: isize) -> PyResult<Node> {
        let len = self.doc.len() as isize;
        let i = if index < 0 { index + len } else { index };
        if i < 0 || i >= len {
            return Err(PyIndexError::new_err("tag index out of range"));
        }
        Ok(Node {
            doc: self.doc.clone(),
            index: i as u32,
        })
    }

    fn __iter__(&self) -> NodeIterator {
        NodeIterator {
            doc: self.doc.clone(),
            next: 0,
        }
    }

    fn __repr__(&self) -> String {
        format!(
            "<Document url={:?} tags={}>",
            self.doc.url(),
            self.doc.len()
        )
    }

    /// The first tag that matches: by name (any name, case-insensitive) and the keyword criteria; or None.
    #[pyo3(signature = (name = None, **kwargs))]
    fn find(
        &self,
        name: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Option<Node>> {
        let c = criteria(name, kwargs)?;
        Ok(node_of(&self.doc, self.doc.find(c.query())))
    }

    /// All tags that match, in document order.
    #[pyo3(signature = (name = None, **kwargs))]
    fn find_all(
        &self,
        name: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Vec<Node>> {
        let c = criteria(name, kwargs)?;
        Ok(nodes_of(&self.doc, self.doc.find_all(c.query())))
    }

    /// The tags that match the CSS selector (querySelectorAll).
    fn css(&self, selector: &str) -> PyResult<Vec<Node>> {
        Ok(nodes_of(&self.doc, css(selector)?.all(&self.doc)))
    }

    /// The first tag that matches the CSS selector (querySelector), or None.
    fn css_first(&self, selector: &str) -> PyResult<Option<Node>> {
        Ok(node_of(&self.doc, css(selector)?.first(&self.doc)))
    }

    /// The tags the XPath expression selects.
    fn xpath(&self, expression: &str) -> PyResult<Vec<Node>> {
        let q = xpath(expression)?;
        check_node_set(&q)?;
        evaluate(|| nodes_of(&self.doc, q.nodes(&self.doc)))
    }

    /// The first tag the XPath expression selects, or None.
    fn xpath_first(&self, expression: &str) -> PyResult<Option<Node>> {
        Ok(self.xpath(expression)?.into_iter().next())
    }

    /// The values the XPath expression selects: decoded attributes, text(), visible text of tags, or the result
    /// of count(), sum(), string(), ...
    fn xpath_values(&self, expression: &str) -> PyResult<Vec<String>> {
        let q = xpath(expression)?;
        evaluate(|| q.values(&self.doc))
    }

    /// The first value the XPath expression selects, or "".
    fn xpath_value(&self, expression: &str) -> PyResult<String> {
        let q = xpath(expression)?;
        evaluate(|| q.value(&self.doc).unwrap_or_default())
    }

    // ----- features -----

    /// All forms of the document, in document order.
    fn forms(&self) -> Vec<Form> {
        forms_of(&self.doc, self.doc.forms())
    }

    /// The whole document as Markdown (CommonMark with the GitHub tables, strikethrough and task lists).
    #[pyo3(signature = (*, links = true, images = true))]
    fn markdown(&self, py: Python<'_>, links: bool, images: bool) -> String {
        let doc = &self.doc;
        py.detach(|| doc.markdown_with(fh::MarkdownOptions { links, images }))
    }

    /// The whole document made safe to put in a page.
    #[pyo3(signature = (*, allowed_tags = None, allowed_attributes = None, url_attributes = None,
        allowed_schemes = None, allowed_css_properties = None, removed_with_content = None,
        allow_data_attributes = None, allow_data_images = None, absolute_urls = None, link_rel = None), text_signature = "($self, *, allowed_tags=None, allowed_attributes=None, url_attributes=None, allowed_schemes=None, allowed_css_properties=None, removed_with_content=None, allow_data_attributes=False, allow_data_images=False, absolute_urls=True, link_rel=None)")]
    #[allow(clippy::too_many_arguments)]
    fn sanitize(
        &self,
        py: Python<'_>,
        allowed_tags: Option<&Bound<'_, PyAny>>,
        allowed_attributes: Option<&Bound<'_, PyAny>>,
        url_attributes: Option<&Bound<'_, PyAny>>,
        allowed_schemes: Option<&Bound<'_, PyAny>>,
        allowed_css_properties: Option<&Bound<'_, PyAny>>,
        removed_with_content: Option<&Bound<'_, PyAny>>,
        allow_data_attributes: Option<&Bound<'_, PyAny>>,
        allow_data_images: Option<&Bound<'_, PyAny>>,
        absolute_urls: Option<&Bound<'_, PyAny>>,
        link_rel: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<String> {
        let options = sanitize_options(SanitizeArgs {
            allowed_tags,
            allowed_attributes,
            url_attributes,
            allowed_schemes,
            allowed_css_properties,
            removed_with_content,
            allow_data_attributes,
            allow_data_images,
            absolute_urls,
            link_rel,
        })?;
        let doc = &self.doc;
        Ok(py.detach(|| doc.sanitize_with(options.get())))
    }

    /// The structured data of the page read from its <script type="application/ld+json"> blocks.
    fn json_ld(&self, py: Python<'_>) -> StructuredData {
        let doc = &self.doc;
        StructuredData::new(py.detach(|| doc.json_ld()))
    }

    /// The main content of the page by the method of Mozilla's Readability; None when no text was found.
    fn article(&self, py: Python<'_>) -> Option<ReadableArticle> {
        let doc = &self.doc;
        py.detach(|| doc.article())
            .map(|a| ReadableArticle::new(py, a))
    }

    /// A quick test of whether the page has an article to take (Readability's isProbablyReaderable).
    #[pyo3(signature = (**kwargs), text_signature = "($self, *, min_content_length=140, min_score=20.0)")]
    fn is_probably_readable(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<bool> {
        let (length, score) = readable_args(kwargs)?;
        let doc = &self.doc;
        Ok(py.detach(|| readable(doc, length, score)))
    }
}

fn check_node_set(q: &fh::XPathQuery) -> PyResult<()> {
    if q.is_node_set() {
        Ok(())
    } else {
        Err(XPathError::new_err(format!(
            "the XPath {:?} gives a number, string or boolean, not tags; use xpath_value()",
            q.as_str()
        )))
    }
}

#[pyclass(module = "fasthtmlparser")]
struct NodeIterator {
    doc: Arc<fh::Document>,
    next: usize,
}

#[pymethods]
impl NodeIterator {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__(&mut self) -> Option<Node> {
        if self.next >= self.doc.len() {
            return None;
        }
        self.next += 1;
        Some(Node {
            doc: self.doc.clone(),
            index: self.next as u32 - 1,
        })
    }
}

// ----- Node -----

/// One tag of a document. Positions are byte offsets into the UTF-8 source.
#[pyclass(frozen, module = "fasthtmlparser")]
struct Node {
    doc: Arc<fh::Document>,
    index: u32,
}

impl Node {
    fn node(&self) -> fh::Node<'_> {
        self.doc.node(self.index as usize)
    }

    fn wrap(&self, n: Option<fh::Node<'_>>) -> Option<Node> {
        node_of(&self.doc, n)
    }
}

#[pymethods]
impl Node {
    /// The lower-case tag name ("div", "!--" for comments, "custom-tag", ...).
    #[getter]
    fn name(&self) -> &str {
        self.node().name()
    }

    /// The position of the tag in the document.
    #[getter]
    fn index(&self) -> usize {
        self.index as usize
    }

    /// The nesting depth: 0 for top-level tags.
    #[getter]
    fn depth(&self) -> usize {
        self.node().depth()
    }

    /// The byte offsets of the opening '<' and of the last '>' in the UTF-8 source.
    #[getter]
    fn pos(&self) -> (usize, usize) {
        self.node().pos()
    }

    /// The visible text with entities decoded and whitespace collapsed.
    #[getter]
    fn text(&self) -> String {
        self.node().text().into_owned()
    }

    /// The text with the visible line structure kept: <br> and block elements give new lines, p and headings
    /// paragraphs.
    #[getter]
    fn text_line_breaks(&self) -> String {
        self.node().text_line_breaks()
    }

    /// The inner HTML (trimmed); "" for tags that are not closed.
    #[getter]
    fn body(&self) -> &str {
        self.node().body()
    }

    /// The source of the whole element; "" for tags that are not closed.
    #[getter]
    fn outer_html(&self) -> &str {
        self.node().outer_html()
    }

    /// The opening tag without '<' and '>': the name and the attributes.
    #[getter]
    fn source(&self) -> &str {
        self.node().source()
    }

    /// The attributes as a dict of decoded values, names in lower case (the first one of a repeated name wins).
    #[getter]
    fn attrs<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        let n = self.node();
        for (name, _) in n.attrs() {
            let key = name.to_lowercase();
            if !d.contains(&key)? {
                d.set_item(&key, n.attr(name).as_ref())?;
            }
        }
        Ok(d)
    }

    /// The decoded value of the first attribute with the name (case-insensitive); "" when it is missing or empty.
    fn attr(&self, name: &str) -> String {
        self.node().attr(name).into_owned()
    }

    /// The value of the attribute as written in the source.
    fn attr_raw(&self, name: &str) -> &str {
        self.node().attr_raw(name)
    }

    /// Whether one of the space-separated classes equals class_ (case-insensitive).
    fn has_class(&self, class_: &str) -> bool {
        self.node().has_class(class_)
    }

    /// The link a browser follows: href decoded and made absolute against the page URL.
    #[getter]
    fn href(&self) -> String {
        self.node().href()
    }

    /// src decoded and made absolute against the page URL.
    #[getter]
    fn src(&self) -> String {
        self.node().src()
    }

    /// href resolved against base_url instead of the page URL.
    fn href_from(&self, base_url: &str) -> String {
        self.node().href_from(base_url)
    }

    /// src resolved against base_url instead of the page URL.
    fn src_from(&self, base_url: &str) -> String {
        self.node().src_from(base_url)
    }

    /// The address of a mailto: link, or "".
    #[getter]
    fn mailto(&self) -> String {
        self.node().href_mail_to()
    }

    /// The number of a tel: link, or "".
    #[getter]
    fn tel(&self) -> String {
        self.node().href_telephone()
    }

    /// The source text right after the tag up to the next '<'.
    #[getter]
    fn text_after(&self) -> &str {
        self.node().text_after_tag_until_next_one()
    }

    // ----- navigation -----

    /// The enclosing tag, or None.
    #[getter]
    fn parent(&self) -> Option<Node> {
        self.wrap(self.node().parent())
    }

    /// The direct children.
    #[getter]
    fn children(&self) -> Vec<Node> {
        nodes_of(&self.doc, self.node().children())
    }

    /// Whether another tag starts inside this one.
    #[getter]
    fn has_children(&self) -> bool {
        self.node().has_children()
    }

    /// The tag that follows in document order (the first child, if there is one), or None.
    #[getter]
    fn next(&self) -> Option<Node> {
        self.wrap(self.node().next())
    }

    /// The tag before this one in document order, or None.
    #[getter]
    fn previous(&self) -> Option<Node> {
        self.wrap(self.node().previous())
    }

    /// The next tag at the same level inside the same parent, or None.
    #[getter]
    fn next_sibling(&self) -> Option<Node> {
        self.wrap(self.node().next_sibling())
    }

    /// The previous tag at the same level inside the same parent, or None.
    #[getter]
    fn previous_sibling(&self) -> Option<Node> {
        self.wrap(self.node().previous_sibling())
    }

    // ----- search -----

    /// The first tag inside this one that matches, or None.
    #[pyo3(signature = (name = None, **kwargs))]
    fn find(
        &self,
        name: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Option<Node>> {
        let c = criteria(name, kwargs)?;
        Ok(self.wrap(self.node().find(c.query())))
    }

    /// All tags inside this one that match.
    #[pyo3(signature = (name = None, **kwargs))]
    fn find_all(
        &self,
        name: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Vec<Node>> {
        let c = criteria(name, kwargs)?;
        Ok(nodes_of(&self.doc, self.node().find_all(c.query())))
    }

    /// Whether this tag matches.
    #[pyo3(signature = (name = None, **kwargs))]
    fn matches(&self, name: Option<String>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<bool> {
        let c = criteria(name, kwargs)?;
        Ok(self.node().is(c.query()))
    }

    /// The nearest enclosing tag that matches, or None.
    #[pyo3(signature = (name = None, **kwargs))]
    fn find_parent(
        &self,
        name: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Option<Node>> {
        let c = criteria(name, kwargs)?;
        Ok(self.wrap(self.node().parent_matching(c.query())))
    }

    /// The first tag after the end of this one that matches (tags inside it are skipped), or None.
    #[pyo3(signature = (name = None, **kwargs))]
    fn find_next(
        &self,
        name: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Option<Node>> {
        let c = criteria(name, kwargs)?;
        Ok(self.wrap(self.node().next_matching(c.query())))
    }

    /// The next sibling that matches, or None.
    #[pyo3(signature = (name = None, **kwargs))]
    fn find_next_sibling(
        &self,
        name: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Option<Node>> {
        let c = criteria(name, kwargs)?;
        Ok(self.wrap(self.node().next_sibling_matching(c.query())))
    }

    /// The nearest previous sibling that matches, or None.
    #[pyo3(signature = (name = None, **kwargs))]
    fn find_previous_sibling(
        &self,
        name: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Option<Node>> {
        let c = criteria(name, kwargs)?;
        Ok(self.wrap(self.node().previous_sibling_matching(c.query())))
    }

    /// The source between the end of this tag and the next tag that matches; "" when there is none.
    #[pyo3(signature = (name = None, **kwargs))]
    fn text_after_until(
        &self,
        name: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<String> {
        let c = criteria(name, kwargs)?;
        Ok(self.node().text_after_until(c.query()).to_string())
    }

    /// The tags inside this one that match the CSS selector.
    fn css(&self, selector: &str) -> PyResult<Vec<Node>> {
        Ok(nodes_of(&self.doc, css(selector)?.all_in(self.node())))
    }

    /// The first tag inside this one that matches the CSS selector, or None.
    fn css_first(&self, selector: &str) -> PyResult<Option<Node>> {
        Ok(self.wrap(css(selector)?.first_in(self.node())))
    }

    /// Whether this tag matches the CSS selector (element.matches()).
    fn css_matches(&self, selector: &str) -> PyResult<bool> {
        Ok(css(selector)?.matches(self.node()))
    }

    /// The tags the XPath expression selects, relative paths starting at this tag.
    fn xpath(&self, expression: &str) -> PyResult<Vec<Node>> {
        let q = xpath(expression)?;
        check_node_set(&q)?;
        evaluate(|| nodes_of(&self.doc, q.nodes_from(self.node())))
    }

    /// The first tag the XPath expression selects from this tag, or None.
    fn xpath_first(&self, expression: &str) -> PyResult<Option<Node>> {
        Ok(self.xpath(expression)?.into_iter().next())
    }

    /// The values the XPath expression selects from this tag.
    fn xpath_values(&self, expression: &str) -> PyResult<Vec<String>> {
        let q = xpath(expression)?;
        evaluate(|| q.values_from(self.node()))
    }

    /// The first value the XPath expression selects from this tag, or "".
    fn xpath_value(&self, expression: &str) -> PyResult<String> {
        let q = xpath(expression)?;
        evaluate(|| q.value_from(self.node()).unwrap_or_default())
    }

    // ----- features -----

    /// All attributes in source order, as a browser reads them: names in lower case, values decoded, and of
    /// attributes with the same name only the first one.
    fn attributes(&self) -> Vec<Attribute> {
        self.node()
            .attributes()
            .into_iter()
            .map(|a| Attribute {
                body: a.body().to_owned(),
                has_value: a.has_value(),
                name: a.name.into_owned(),
                value: a.value.into_owned(),
            })
            .collect()
    }

    /// The form of the tag: the tag itself when it is a <form>; for a control with form="id" the form with that id;
    /// otherwise the nearest enclosing <form>. None when there is none.
    fn form(&self) -> Option<Form> {
        self.node().form().map(|f| Form {
            doc: self.doc.clone(),
            index: f.node().index() as u32,
        })
    }

    /// The forms inside this tag, in document order.
    fn forms(&self) -> Vec<Form> {
        forms_of(&self.doc, self.node().forms())
    }

    /// The tag as Markdown: the tag itself with its content. "" when nothing in it is shown.
    #[pyo3(signature = (*, links = true, images = true))]
    fn markdown(&self, py: Python<'_>, links: bool, images: bool) -> String {
        py.detach(|| {
            self.node()
                .markdown_with(fh::MarkdownOptions { links, images })
        })
    }

    /// The tag with its content, sanitized; the tag itself is kept only when it is allowed.
    #[pyo3(signature = (*, allowed_tags = None, allowed_attributes = None, url_attributes = None,
        allowed_schemes = None, allowed_css_properties = None, removed_with_content = None,
        allow_data_attributes = None, allow_data_images = None, absolute_urls = None, link_rel = None), text_signature = "($self, *, allowed_tags=None, allowed_attributes=None, url_attributes=None, allowed_schemes=None, allowed_css_properties=None, removed_with_content=None, allow_data_attributes=False, allow_data_images=False, absolute_urls=True, link_rel=None)")]
    #[allow(clippy::too_many_arguments)]
    fn sanitize(
        &self,
        py: Python<'_>,
        allowed_tags: Option<&Bound<'_, PyAny>>,
        allowed_attributes: Option<&Bound<'_, PyAny>>,
        url_attributes: Option<&Bound<'_, PyAny>>,
        allowed_schemes: Option<&Bound<'_, PyAny>>,
        allowed_css_properties: Option<&Bound<'_, PyAny>>,
        removed_with_content: Option<&Bound<'_, PyAny>>,
        allow_data_attributes: Option<&Bound<'_, PyAny>>,
        allow_data_images: Option<&Bound<'_, PyAny>>,
        absolute_urls: Option<&Bound<'_, PyAny>>,
        link_rel: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<String> {
        let options = sanitize_options(SanitizeArgs {
            allowed_tags,
            allowed_attributes,
            url_attributes,
            allowed_schemes,
            allowed_css_properties,
            removed_with_content,
            allow_data_attributes,
            allow_data_images,
            absolute_urls,
            link_rel,
        })?;
        Ok(py.detach(|| self.node().sanitize_with(options.get())))
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        match other.cast::<Node>() {
            Ok(o) => {
                let o = o.get();
                Arc::ptr_eq(&self.doc, &o.doc) && self.index == o.index
            }
            Err(_) => false,
        }
    }

    fn __hash__(&self) -> u64 {
        (Arc::as_ptr(&self.doc) as u64) ^ ((self.index as u64) << 1)
    }

    fn __repr__(&self) -> String {
        let source = self.node().source();
        let short: String = source.chars().take(80).collect();
        let more = if short.len() < source.len() {
            "..."
        } else {
            ""
        };
        format!("<Node {} <{short}{more}>>", self.index)
    }
}

// ----- compiled queries -----

/// A target of a compiled query: a Document or a Node.
enum Target {
    Doc(Arc<fh::Document>),
    Node(Arc<fh::Document>, u32),
}

fn target_of(obj: &Bound<'_, PyAny>) -> PyResult<Target> {
    if let Ok(d) = obj.cast::<Document>() {
        return Ok(Target::Doc(d.get().doc.clone()));
    }
    if let Ok(n) = obj.cast::<Node>() {
        let n = n.get();
        return Ok(Target::Node(n.doc.clone(), n.index));
    }
    Err(PyTypeError::new_err("expected a Document or a Node"))
}

/// A compiled CSS selector: compile once, use on any number of pages and threads.
#[pyclass(frozen, module = "fasthtmlparser")]
struct CssQuery {
    q: Arc<fh::CssQuery>,
}

#[pymethods]
impl CssQuery {
    #[new]
    fn new(selector: &str) -> PyResult<CssQuery> {
        let q = fh::CssQuery::compile(selector)
            .map_err(|e| CssSelectorError::new_err(e.to_string()))?;
        Ok(CssQuery { q: Arc::new(q) })
    }

    /// The selector source.
    #[getter]
    fn selector(&self) -> &str {
        self.q.as_str()
    }

    /// The matching tags in a document, or inside a node.
    #[pyo3(signature = (target, /))]
    fn all(&self, target: &Bound<'_, PyAny>) -> PyResult<Vec<Node>> {
        Ok(match target_of(target)? {
            Target::Doc(d) => nodes_of(&d, self.q.all(&d)),
            Target::Node(d, i) => nodes_of(&d, self.q.all_in(d.node(i as usize))),
        })
    }

    /// The first matching tag in a document, or inside a node, or None.
    #[pyo3(signature = (target, /))]
    fn first(&self, target: &Bound<'_, PyAny>) -> PyResult<Option<Node>> {
        Ok(match target_of(target)? {
            Target::Doc(d) => node_of(&d, self.q.first(&d)),
            Target::Node(d, i) => node_of(&d, self.q.first_in(d.node(i as usize))),
        })
    }

    /// Whether the tag matches (element.matches()).
    #[pyo3(signature = (node, /))]
    fn matches(&self, node: &Bound<'_, Node>) -> bool {
        self.q.matches(node.get().node())
    }

    fn __repr__(&self) -> String {
        format!("CssQuery({:?})", self.q.as_str())
    }
}

/// A compiled XPath 1.0 expression: compile once, use on any number of pages and threads.
#[pyclass(frozen, module = "fasthtmlparser")]
struct XPathQuery {
    q: Arc<fh::XPathQuery>,
}

#[pymethods]
impl XPathQuery {
    #[new]
    fn new(expression: &str) -> PyResult<XPathQuery> {
        let q =
            fh::XPathQuery::compile(expression).map_err(|e| XPathError::new_err(e.to_string()))?;
        Ok(XPathQuery { q: Arc::new(q) })
    }

    /// The expression source.
    #[getter]
    fn expression(&self) -> &str {
        self.q.as_str()
    }

    /// Whether the expression gives tags (a node-set), not a number, string or boolean.
    #[getter]
    fn is_node_set(&self) -> bool {
        self.q.is_node_set()
    }

    /// The selected tags, evaluated on a document or from a node.
    #[pyo3(signature = (target, /))]
    fn nodes(&self, target: &Bound<'_, PyAny>) -> PyResult<Vec<Node>> {
        check_node_set(&self.q)?;
        match target_of(target)? {
            Target::Doc(d) => evaluate(|| nodes_of(&d, self.q.nodes(&d))),
            Target::Node(d, i) => evaluate(|| nodes_of(&d, self.q.nodes_from(d.node(i as usize)))),
        }
    }

    /// The values of the selected nodes, or the result of the expression as one value.
    #[pyo3(signature = (target, /))]
    fn values(&self, target: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
        match target_of(target)? {
            Target::Doc(d) => evaluate(|| self.q.values(&d)),
            Target::Node(d, i) => evaluate(|| self.q.values_from(d.node(i as usize))),
        }
    }

    /// The value of the first selected node, or the result of the expression; None when it selects nothing.
    #[pyo3(signature = (target, /))]
    fn value(&self, target: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
        match target_of(target)? {
            Target::Doc(d) => evaluate(|| self.q.value(&d)),
            Target::Node(d, i) => evaluate(|| self.q.value_from(d.node(i as usize))),
        }
    }

    fn __repr__(&self) -> String {
        format!("XPathQuery({:?})", self.q.as_str())
    }
}

// ----- attributes -----

/// An attribute of a tag, as Node.attributes() returns it: the name in lower case and the value decoded, as a
/// browser reads them. `name, value = attribute` unpacks it.
#[pyclass(frozen, module = "fasthtmlparser")]
struct Attribute {
    name: String,
    value: String,
    body: String,
    has_value: bool,
}

impl Attribute {
    fn key<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        (&self.name, &self.value, &self.body, self.has_value).into_pyobject(py)
    }
}

#[pymethods]
impl Attribute {
    /// The name in lower case (DATA-ID: data-id).
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }

    /// The value with character references decoded, as Node.attr() returns it; "" for an attribute without a value.
    #[getter]
    fn value(&self) -> &str {
        &self.value
    }

    /// The value exactly as written in the source, as Node.attr_raw() returns it.
    #[getter]
    fn body(&self) -> &str {
        &self.body
    }

    /// Whether the attribute has a value: False for <input disabled>, True for disabled="".
    #[getter]
    fn has_value(&self) -> bool {
        self.has_value
    }

    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyIterator>> {
        PyTuple::new(py, [&self.name, &self.value])?.try_iter()
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        match other.cast::<Attribute>() {
            Ok(o) => {
                let o = o.get();
                self.name == o.name
                    && self.value == o.value
                    && self.body == o.body
                    && self.has_value == o.has_value
            }
            Err(_) => false,
        }
    }

    fn __hash__(&self, py: Python<'_>) -> PyResult<isize> {
        self.key(py)?.hash()
    }

    fn __str__(&self) -> String {
        if self.has_value {
            format!("{}=\"{}\"", self.name, self.value)
        } else {
            self.name.clone()
        }
    }

    fn __repr__(&self) -> String {
        format!("<Attribute {}>", self.__str__())
    }
}

// ----- forms -----

fn forms_of(doc: &Arc<fh::Document>, forms: Vec<fh::Form<'_>>) -> Vec<Form> {
    forms
        .into_iter()
        .map(|f| Form {
            doc: doc.clone(),
            index: f.node().index() as u32,
        })
        .collect()
}

/// A <form> and what a browser would send when it is submitted: action, method, enctype and fields().
#[pyclass(frozen, module = "fasthtmlparser")]
struct Form {
    doc: Arc<fh::Document>,
    index: u32,
}

impl Form {
    fn form(&self) -> fh::Form<'_> {
        self.doc
            .node(self.index as usize)
            .form()
            .expect("the tag is a <form>")
    }
}

#[pymethods]
impl Form {
    /// The form of a <form> node; TypeError for another tag.
    #[new]
    fn new(node: &Bound<'_, PyAny>) -> PyResult<Form> {
        let not_a_form = || PyTypeError::new_err("expected a <form> Node");
        let n = node.cast::<Node>().map_err(|_| not_a_form())?.get();
        match n.node().form() {
            Some(f) if f.node().index() == n.index as usize => Ok(Form {
                doc: n.doc.clone(),
                index: n.index,
            }),
            _ => Err(not_a_form()),
        }
    }

    /// The <form> tag.
    #[getter]
    fn node(&self) -> Node {
        Node {
            doc: self.doc.clone(),
            index: self.index,
        }
    }

    /// The URL the form is sent to: the action attribute made absolute against the page URL, or the page URL.
    #[getter]
    fn action(&self) -> String {
        self.form().action()
    }

    /// "get" (the default), "post" or "dialog", in lower case.
    #[getter]
    fn method(&self) -> &'static str {
        self.form().method()
    }

    /// "application/x-www-form-urlencoded" (the default), "multipart/form-data" or "text/plain".
    #[getter]
    fn enctype(&self) -> &'static str {
        self.form().enctype()
    }

    /// The controls of the form in document order, those outside it that name it with form="id" included.
    fn controls(&self) -> Vec<Node> {
        nodes_of(&self.doc, self.form().controls())
    }

    /// The (name, value) pairs a browser sends when the form is submitted, in document order.
    #[pyo3(signature = (submitter = None))]
    fn fields(&self, submitter: Option<&Bound<'_, PyAny>>) -> PyResult<Vec<(String, String)>> {
        let submitter = match submitter {
            None => None,
            Some(s) if s.is_none() => None,
            Some(s) => {
                let n = s
                    .cast::<Node>()
                    .map_err(|_| PyTypeError::new_err("submitter must be a Node or None"))?
                    .get();
                if Arc::ptr_eq(&n.doc, &self.doc) {
                    Some(n.index as usize)
                } else {
                    None
                }
            }
        };
        Ok(self.form().fields(submitter.map(|i| self.doc.node(i))))
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        match other.cast::<Form>() {
            Ok(o) => {
                let o = o.get();
                Arc::ptr_eq(&self.doc, &o.doc) && self.index == o.index
            }
            Err(_) => false,
        }
    }

    fn __hash__(&self) -> u64 {
        ((Arc::as_ptr(&self.doc) as u64) ^ ((self.index as u64) << 1)).rotate_left(7)
    }

    fn __str__(&self) -> String {
        let f = self.form();
        format!("{} {}", f.method().to_uppercase(), f.action())
    }

    fn __repr__(&self) -> String {
        format!("<Form {}>", self.__str__())
    }
}

// ----- sanitize -----

/// The keyword arguments of sanitize() and sanitize_html().
struct SanitizeArgs<'a, 'py> {
    allowed_tags: Option<&'a Bound<'py, PyAny>>,
    allowed_attributes: Option<&'a Bound<'py, PyAny>>,
    url_attributes: Option<&'a Bound<'py, PyAny>>,
    allowed_schemes: Option<&'a Bound<'py, PyAny>>,
    allowed_css_properties: Option<&'a Bound<'py, PyAny>>,
    removed_with_content: Option<&'a Bound<'py, PyAny>>,
    allow_data_attributes: Option<&'a Bound<'py, PyAny>>,
    allow_data_images: Option<&'a Bound<'py, PyAny>>,
    absolute_urls: Option<&'a Bound<'py, PyAny>>,
    link_rel: Option<&'a Bound<'py, PyAny>>,
}

static DEFAULT_SANITIZE: LazyLock<fh::SanitizeOptions> = LazyLock::new(Default::default);

/// The options: the shared default ones when no argument changes them.
enum Options {
    Default,
    Own(Box<fh::SanitizeOptions>),
}

impl Options {
    fn get(&self) -> &fh::SanitizeOptions {
        match self {
            Options::Default => &DEFAULT_SANITIZE,
            Options::Own(o) => o,
        }
    }
}

/// A set of names (any iterable of str but a str itself), or the default when None.
fn name_set(
    name: &str,
    value: Option<&Bound<'_, PyAny>>,
    default: &HashSet<String>,
) -> PyResult<HashSet<String>> {
    let Some(value) = value.filter(|v| !v.is_none()) else {
        return Ok(default.clone());
    };
    let not_a_set =
        || PyTypeError::new_err(format!("{name} must be a set (or another iterable) of str"));
    if value.is_instance_of::<PyString>() || value.is_instance_of::<PyBytes>() {
        return Err(not_a_set());
    }
    let mut out = HashSet::new();
    for v in value.try_iter().map_err(|_| not_a_set())? {
        let v = v?;
        let s = v
            .cast::<PyString>()
            .map_err(|_| PyTypeError::new_err(format!("{name} must hold str")))?;
        out.insert(s.to_str()?.to_owned());
    }
    Ok(out)
}

fn flag(value: Option<&Bound<'_, PyAny>>, default: bool) -> PyResult<bool> {
    match value {
        None => Ok(default),
        Some(v) => v.is_truthy(),
    }
}

fn sanitize_options(a: SanitizeArgs<'_, '_>) -> PyResult<Options> {
    let set = |v: Option<&Bound<'_, PyAny>>| v.is_some_and(|v| !v.is_none());
    let link_rel = match a.link_rel.filter(|v| !v.is_none()) {
        None => None,
        Some(v) => Some(
            v.cast::<PyString>()
                .map_err(|_| PyTypeError::new_err("link_rel must be a str or None"))?
                .to_str()?
                .to_owned(),
        ),
    };
    let data_attributes = flag(a.allow_data_attributes, false)?;
    let data_images = flag(a.allow_data_images, false)?;
    let absolute_urls = flag(a.absolute_urls, true)?;
    if !set(a.allowed_tags)
        && !set(a.allowed_attributes)
        && !set(a.url_attributes)
        && !set(a.allowed_schemes)
        && !set(a.allowed_css_properties)
        && !set(a.removed_with_content)
        && !data_attributes
        && !data_images
        && absolute_urls
        && link_rel.is_none()
    {
        return Ok(Options::Default);
    }
    let d = &*DEFAULT_SANITIZE;
    Ok(Options::Own(Box::new(fh::SanitizeOptions {
        allowed_tags: name_set("allowed_tags", a.allowed_tags, &d.allowed_tags)?,
        allowed_attributes: name_set(
            "allowed_attributes",
            a.allowed_attributes,
            &d.allowed_attributes,
        )?,
        url_attributes: name_set("url_attributes", a.url_attributes, &d.url_attributes)?,
        allowed_schemes: name_set("allowed_schemes", a.allowed_schemes, &d.allowed_schemes)?,
        allowed_css_properties: name_set(
            "allowed_css_properties",
            a.allowed_css_properties,
            &d.allowed_css_properties,
        )?,
        removed_with_content: name_set(
            "removed_with_content",
            a.removed_with_content,
            &d.removed_with_content,
        )?,
        allow_data_attributes: data_attributes,
        allow_data_images: data_images,
        absolute_urls,
        link_rel,
    })))
}

fn frozenset<'py>(py: Python<'py>, names: &[&str]) -> PyResult<Bound<'py, PyFrozenSet>> {
    PyFrozenSet::new(py, names)
}

// ----- readability -----

/// min_content_length and min_score: keywords only, and None is not a value (the arguments are checked as in the
/// pure-Python package).
fn readable_args(kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<(usize, f64)> {
    let mut min_content_length = None;
    let mut min_score = None;
    for (key, value) in kwargs.into_iter().flat_map(|k| k.iter()) {
        match key.extract::<String>()?.as_str() {
            "min_content_length" => min_content_length = Some(value),
            "min_score" => min_score = Some(value),
            other => {
                return Err(PyTypeError::new_err(format!(
                    "unexpected keyword argument '{other}' (the options are min_content_length, min_score)"
                )))
            }
        }
    }
    let length = match min_content_length {
        None => 140,
        Some(v) => {
            if !v.is_instance_of::<PyInt>() || v.is_instance_of::<PyBool>() {
                return Err(PyTypeError::new_err("min_content_length must be an int"));
            }
            // a negative length counts every paragraph, as 0 does
            let n: i128 = v.extract().unwrap_or(i128::MAX);
            n.clamp(0, usize::MAX as i128) as usize
        }
    };
    let score = match min_score {
        None => 20.0,
        Some(v) => {
            if !(v.is_instance_of::<PyInt>() || v.is_instance_of::<PyFloat>())
                || v.is_instance_of::<PyBool>()
            {
                return Err(PyTypeError::new_err("min_score must be a number"));
            }
            v.extract::<f64>()?
        }
    };
    Ok((length, score))
}

fn readable(doc: &fh::Document, min_content_length: usize, min_score: f64) -> bool {
    !doc.is_empty() && doc.is_probably_readable_with(min_content_length, min_score)
}

/// The main content of a page, as article() found it, and what the page says about it.
///
/// The fields are str objects made once, so that `article.markdown is article.markdown`, as in the pure-Python package.
#[pyclass(frozen, module = "fasthtmlparser")]
struct ReadableArticle {
    article: fh::Article,
    title: Option<Py<PyString>>,
    byline: Option<Py<PyString>>,
    excerpt: Option<Py<PyString>>,
    site_name: Option<Py<PyString>>,
    published_time: Option<Py<PyString>>,
    image: Option<Py<PyString>>,
    language: Option<Py<PyString>>,
    content: Py<PyString>,
    text_content: PyOnceLock<Py<PyString>>,
    markdown: PyOnceLock<Py<PyString>>,
}

impl ReadableArticle {
    fn new(py: Python<'_>, article: fh::Article) -> ReadableArticle {
        let s = |v: &Option<String>| v.as_deref().map(|t| PyString::new(py, t).unbind());
        ReadableArticle {
            title: s(&article.title),
            byline: s(&article.byline),
            excerpt: s(&article.excerpt),
            site_name: s(&article.site_name),
            published_time: s(&article.published_time),
            image: s(&article.image),
            language: s(&article.language),
            content: PyString::new(py, &article.content).unbind(),
            text_content: PyOnceLock::new(),
            markdown: PyOnceLock::new(),
            article,
        }
    }
}

fn field(py: Python<'_>, v: &Option<Py<PyString>>) -> Option<Py<PyString>> {
    v.as_ref().map(|s| s.clone_ref(py))
}

#[pymethods]
impl ReadableArticle {
    /// From the metadata (JSON-LD, Open Graph, Twitter, Dublin Core), otherwise the <title> without the site name,
    /// or the only <h1>.
    #[getter]
    fn title(&self, py: Python<'_>) -> Option<Py<PyString>> {
        field(py, &self.title)
    }

    /// The author: from the metadata, otherwise from a byline in the page ("By John Smith").
    #[getter]
    fn byline(&self, py: Python<'_>) -> Option<Py<PyString>> {
        field(py, &self.byline)
    }

    /// A short description: from the metadata, otherwise the first paragraph of the article.
    #[getter]
    fn excerpt(&self, py: Python<'_>) -> Option<Py<PyString>> {
        field(py, &self.excerpt)
    }

    /// og:site_name, the publisher in JSON-LD.
    #[getter]
    fn site_name(&self, py: Python<'_>) -> Option<Py<PyString>> {
        field(py, &self.site_name)
    }

    /// As the page gives it (datePublished, article:published_time), usually ISO 8601.
    #[getter]
    fn published_time(&self, py: Python<'_>) -> Option<Py<PyString>> {
        field(py, &self.published_time)
    }

    /// The main image (og:image, twitter:image, JSON-LD): an http(s) address, absolute when the page has a URL.
    #[getter]
    fn image(&self, py: Python<'_>) -> Option<Py<PyString>> {
        field(py, &self.image)
    }

    /// <html lang>.
    #[getter]
    fn language(&self, py: Python<'_>) -> Option<Py<PyString>> {
        field(py, &self.language)
    }

    /// The article as clean HTML, written by the sanitizer. Safe to show.
    #[getter]
    fn content(&self, py: Python<'_>) -> Py<PyString> {
        self.content.clone_ref(py)
    }

    /// The text of the article, with its paragraphs and lines.
    #[getter]
    fn text_content(&self, py: Python<'_>) -> Py<PyString> {
        self.text_content
            .get_or_init(py, || {
                PyString::new(py, self.article.text_content()).unbind()
            })
            .clone_ref(py)
    }

    /// The article as Markdown.
    #[getter]
    fn markdown(&self, py: Python<'_>) -> Py<PyString> {
        if let Some(m) = self.markdown.get(py) {
            return m.clone_ref(py);
        }
        let m = py.detach(|| self.article.markdown());
        self.markdown
            .get_or_init(py, || PyString::new(py, &m).unbind())
            .clone_ref(py)
    }

    /// len(text_content).
    #[getter]
    fn length(&self) -> usize {
        self.article.text_content().chars().count()
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let title = self.article.title.as_deref().into_pyobject(py)?.repr()?;
        Ok(format!(
            "<ReadableArticle {title} ({} chars)>",
            self.length()
        ))
    }
}

// ----- JSON-LD -----

static DECIMAL: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
static SOURCE_ENUM: PyOnceLock<Py<PyAny>> = PyOnceLock::new();

fn decimal<'py>(py: Python<'py>, text: &str) -> PyResult<Bound<'py, PyAny>> {
    DECIMAL.import(py, "decimal", "Decimal")?.call1((text,))
}

fn source_enum(py: Python<'_>, source: fh::StructuredDataSource) -> PyResult<Bound<'_, PyAny>> {
    SOURCE_ENUM
        .import(py, "fasthtmlparser._enums", "StructuredDataSource")?
        .call1((source.to_string(),))
}

/// A JSON value as plain Python, as json.loads(text, parse_float=Decimal) gives it.
fn json_to_python<'py>(py: Python<'py>, v: &fh::JsonValue) -> PyResult<Bound<'py, PyAny>> {
    Ok(match v {
        fh::JsonValue::Null => py.None().into_bound(py),
        fh::JsonValue::Bool(b) => PyBool::new(py, *b).to_owned().into_any(),
        fh::JsonValue::Number(n) => {
            if n.contains(['.', 'e', 'E']) || n.len() > 4000 {
                decimal(py, n)?
            } else {
                py.get_type::<PyInt>().call1((n.as_str(),))?
            }
        }
        fh::JsonValue::String(s) => PyString::new(py, s).into_any(),
        fh::JsonValue::Array(a) => {
            let list = PyList::empty(py);
            for x in a {
                list.append(json_to_python(py, x)?)?;
            }
            list.into_any()
        }
        fh::JsonValue::Object(o) => {
            let d = PyDict::new(py);
            for (name, x) in o {
                d.set_item(name, json_to_python(py, x)?)?;
            }
            d.into_any()
        }
    })
}

/// A block of structured data that could not be read, even after the usual mistakes of sites were put right.
#[pyclass(frozen, module = "fasthtmlparser")]
struct StructuredDataError {
    error: fh::StructuredDataError,
}

#[pymethods]
impl StructuredDataError {
    /// The kind of the block.
    #[getter]
    fn source<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        source_enum(py, self.error.source)
    }

    /// Where the block starts in the page: the UTF-8 byte offset of its '<script'.
    #[getter]
    fn position(&self) -> usize {
        self.error.position
    }

    /// What is wrong, as the JSON reader said it.
    #[getter]
    fn message(&self) -> &str {
        &self.error.message
    }

    fn __str__(&self) -> String {
        format!(
            "{} at {}: {}",
            self.error.source, self.error.position, self.error.message
        )
    }

    fn __repr__(&self) -> String {
        format!("<StructuredDataError {}>", self.__str__())
    }
}

/// The structured data of a page: the items it describes (a product with its offers, breadcrumbs, an article...).
///
/// An item is given as one Python object however it is reached (items, find(), get_item(), a reference), as in the
/// pure-Python package: the objects are kept here by the address of the item's value. They point back to this
/// object, a cycle the garbage collector breaks with __clear__.
#[pyclass(frozen, module = "fasthtmlparser")]
struct StructuredData {
    data: Box<fh::StructuredData>,
    items: Mutex<HashMap<usize, Py<StructuredItem>>>,
}

impl StructuredData {
    fn new(data: fh::StructuredData) -> StructuredData {
        StructuredData {
            data: Box::new(data),
            items: Mutex::new(HashMap::new()),
        }
    }
}

/// The Python object of an item of `owner`.
fn item_of(
    owner: &Bound<'_, StructuredData>,
    item: fh::StructuredItem<'_>,
) -> PyResult<Py<StructuredItem>> {
    let py = owner.py();
    let key = item.value() as *const fh::JsonValue as usize;
    let cache = &owner.get().items;
    if let Some(o) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Ok(o.clone_ref(py));
    }
    // SAFETY: the item borrows from owner.data, a Box that the StructuredData object never changes or drops while it
    // lives, and the StructuredItem object keeps that object alive; the 'static lifetime never leaves the item.
    let item: fh::StructuredItem<'static> = unsafe { std::mem::transmute(item) };
    let made = Py::new(
        py,
        StructuredItem {
            item,
            data: owner.clone().unbind(),
        },
    )?;
    // no Python code runs while the lock is held: an object made by another thread meanwhile wins, ours is dropped after
    let (kept, spare) = {
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        match c.get(&key) {
            Some(o) => (o.clone_ref(py), Some(made)),
            None => {
                c.insert(key, made.clone_ref(py));
                (made, None)
            }
        }
    };
    drop(spare);
    Ok(kept)
}

fn items_of(
    owner: &Bound<'_, StructuredData>,
    items: Vec<fh::StructuredItem<'_>>,
) -> PyResult<Vec<Py<StructuredItem>>> {
    items.into_iter().map(|i| item_of(owner, i)).collect()
}

#[pymethods]
impl StructuredData {
    /// The items at the top of the blocks, in the order of the page; arrays and "@graph" are opened.
    #[getter]
    fn items(slf: &Bound<'_, Self>) -> PyResult<Vec<Py<StructuredItem>>> {
        items_of(slf, slf.get().data.items())
    }

    /// The blocks that could not be read.
    #[getter]
    fn errors(&self) -> Vec<StructuredDataError> {
        self.data
            .errors()
            .iter()
            .map(|e| StructuredDataError { error: e.clone() })
            .collect()
    }

    /// Every item of the type, at the top or inside another one, in the order of the page.
    fn find_all(slf: &Bound<'_, Self>, r#type: &str) -> PyResult<Vec<Py<StructuredItem>>> {
        items_of(slf, slf.get().data.find_all(r#type))
    }

    /// The first item of the type (see find_all), or None.
    fn find(slf: &Bound<'_, Self>, r#type: &str) -> PyResult<Option<Py<StructuredItem>>> {
        slf.get()
            .data
            .find(r#type)
            .map(|i| item_of(slf, i))
            .transpose()
    }

    /// The item with this "@id" as it is written; a reference (an object with only "@id") does not count.
    fn find_by_id(slf: &Bound<'_, Self>, id: &str) -> PyResult<Option<Py<StructuredItem>>> {
        slf.get()
            .data
            .find_by_id(id)
            .map(|i| item_of(slf, i))
            .transpose()
    }

    fn __repr__(&self) -> String {
        format!(
            "<StructuredData items={} errors={}>",
            self.data.len(),
            self.data.errors().len()
        )
    }

    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        // never wait for the lock here; an object left out only keeps the cycle alive until the next collection
        if let Ok(items) = self.items.try_lock() {
            for o in items.values() {
                visit.call(o)?;
            }
        }
        Ok(())
    }

    fn __clear__(&self) {
        let items = std::mem::take(&mut *self.items.lock().unwrap_or_else(|e| e.into_inner()));
        drop(items);
    }
}

/// One item: a product, an offer, a breadcrumb list, an article, a person... with its properties as the page wrote
/// them. Read them through the get_* methods, which take the different ways sites write one thing.
#[pyclass(frozen, module = "fasthtmlparser")]
struct StructuredItem {
    item: fh::StructuredItem<'static>,
    data: Py<StructuredData>,
}

impl StructuredItem {
    /// The item with the lifetime of &self, not 'static.
    fn item(&self) -> fh::StructuredItem<'_> {
        self.item
    }
}

#[pymethods]
impl StructuredItem {
    /// The "@type"s without the schema.org prefix; empty when there is none.
    #[getter]
    fn types(&self) -> Vec<&str> {
        self.item().types()
    }

    /// The "@id" as it is written, trimmed; None when there is none.
    #[getter]
    fn id(&self) -> Option<&str> {
        self.item().id()
    }

    /// Where the item was written.
    #[getter]
    fn source<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        source_enum(py, self.item.source())
    }

    /// The UTF-8 byte offset of the '<script' of its block (of the item at the top for one inside another).
    #[getter]
    fn position(&self) -> usize {
        self.item.position()
    }

    /// The item as a dict: numbers as int or Decimal, of a repeated name the last value, strings as written.
    #[getter]
    fn value<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        json_to_python(py, self.item().value())
    }

    /// The item as compact JSON: numbers and strings as the page wrote them, repeated names kept.
    fn to_json(&self) -> String {
        self.item.value().to_string()
    }

    /// Whether the item is of the type, compared without the schema.org prefix and the case.
    fn is_type(&self, r#type: &str) -> bool {
        self.item.is(r#type)
    }

    /// Whether the item has the property, whatever its value.
    fn has(&self, property: &str) -> bool {
        self.item.has(property)
    }

    /// The value as text; None when missing, empty or an item.
    fn get_string(&self, property: &str) -> Option<String> {
        self.item.get_string(property).map(|s| s.into_owned())
    }

    /// Every value of the property as text (see get_string).
    fn get_strings(&self, property: &str) -> Vec<String> {
        self.item
            .get_strings(property)
            .into_iter()
            .map(|s| s.into_owned())
            .collect()
    }

    /// The value as a decimal.Decimal; None when missing or not a number.
    fn get_decimal<'py>(
        &self,
        py: Python<'py>,
        property: &str,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        self.item
            .get_decimal(property)
            .map(|d| decimal(py, &d.to_string()))
            .transpose()
    }

    /// The value as an address, absolute against the page URL.
    fn get_url(&self, property: &str) -> Option<String> {
        self.item.get_url(property).map(|s| s.into_owned())
    }

    /// Every address of the property (see get_url).
    fn get_urls(&self, property: &str) -> Vec<String> {
        self.item
            .get_urls(property)
            .into_iter()
            .map(|s| s.into_owned())
            .collect()
    }

    /// The first item of the property (see get_items), or None.
    fn get_item(&self, py: Python<'_>, property: &str) -> PyResult<Option<Py<StructuredItem>>> {
        let owner = self.data.bind(py);
        self.item()
            .get_item(property)
            .map(|i| item_of(owner, i))
            .transpose()
    }

    /// The items of the property: one for an object, those of an array; a reference gives the item with that id.
    fn get_items(&self, py: Python<'_>, property: &str) -> PyResult<Vec<Py<StructuredItem>>> {
        items_of(self.data.bind(py), self.item().get_items(property))
    }

    fn __repr__(&self) -> String {
        format!("<StructuredItem {}>", self.item)
    }

    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        visit.call(&self.data)
    }
}

// ----- functions -----

/// The text of a str; a lone surrogate (which UTF-8 cannot hold) becomes U+FFFD, as in the pure-Python package.
fn text_of<'a>(s: &'a Bound<'_, PyString>) -> PyResult<Cow<'a, str>> {
    if let Ok(t) = s.to_str() {
        return Ok(Cow::Borrowed(t));
    }
    let units = s.call_method1("encode", ("utf-16-le", "surrogatepass"))?;
    let units = units.cast::<PyBytes>()?.as_bytes();
    let units: Vec<u16> = units
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    Ok(Cow::Owned(String::from_utf16_lossy(&units)))
}

/// The text of a page given as str or bytes (UTF-8, invalid sequences become U+FFFD).
fn source_of(html: &Bound<'_, PyAny>, function: &str) -> PyResult<String> {
    if let Ok(s) = html.cast::<PyString>() {
        return Ok(text_of(s)?.into_owned());
    }
    if let Ok(b) = html.cast::<PyBytes>() {
        return Ok(String::from_utf8_lossy(b.as_bytes()).into_owned());
    }
    if html.is_instance_of::<PyByteArray>() || html.is_instance_of::<PyMemoryView>() {
        let b = html.py().get_type::<PyBytes>().call1((html,))?;
        let b = b.cast::<PyBytes>()?;
        return Ok(String::from_utf8_lossy(b.as_bytes()).into_owned());
    }
    Err(PyTypeError::new_err(format!(
        "{function}() takes a str or bytes"
    )))
}

fn parse_source(py: Python<'_>, source: String, url: Option<&str>) -> fh::Document {
    let url = url.map(str::to_owned);
    py.detach(move || match url {
        Some(u) => fh::Document::parse_with_url(source, &u),
        None => fh::Document::parse(source),
    })
}

/// An HTML fragment or page as Markdown; see Document.markdown(). "" for "". Links and images stay as written.
#[pyfunction]
#[pyo3(signature = (html, *, links = true, images = true))]
fn html_to_markdown(py: Python<'_>, html: &str, links: bool, images: bool) -> String {
    py.detach(|| fh::html_to_markdown_with(html, fh::MarkdownOptions { links, images }))
}

/// An HTML fragment or page made safe to put in a page; see Document.sanitize(). "" for "". Links stay as written.
#[pyfunction]
#[pyo3(signature = (html, *, allowed_tags = None, allowed_attributes = None, url_attributes = None,
    allowed_schemes = None, allowed_css_properties = None, removed_with_content = None,
    allow_data_attributes = None, allow_data_images = None, absolute_urls = None, link_rel = None), text_signature = "(html, *, allowed_tags=None, allowed_attributes=None, url_attributes=None, allowed_schemes=None, allowed_css_properties=None, removed_with_content=None, allow_data_attributes=False, allow_data_images=False, absolute_urls=True, link_rel=None)")]
#[allow(clippy::too_many_arguments)]
fn sanitize_html(
    py: Python<'_>,
    html: &str,
    allowed_tags: Option<&Bound<'_, PyAny>>,
    allowed_attributes: Option<&Bound<'_, PyAny>>,
    url_attributes: Option<&Bound<'_, PyAny>>,
    allowed_schemes: Option<&Bound<'_, PyAny>>,
    allowed_css_properties: Option<&Bound<'_, PyAny>>,
    removed_with_content: Option<&Bound<'_, PyAny>>,
    allow_data_attributes: Option<&Bound<'_, PyAny>>,
    allow_data_images: Option<&Bound<'_, PyAny>>,
    absolute_urls: Option<&Bound<'_, PyAny>>,
    link_rel: Option<&Bound<'_, PyAny>>,
) -> PyResult<String> {
    let options = sanitize_options(SanitizeArgs {
        allowed_tags,
        allowed_attributes,
        url_attributes,
        allowed_schemes,
        allowed_css_properties,
        removed_with_content,
        allow_data_attributes,
        allow_data_images,
        absolute_urls,
        link_rel,
    })?;
    Ok(py.detach(|| fh::sanitize_html_with(html, options.get())))
}

/// The JSON-LD of an HTML page; see Document.json_ld(). An empty page gives no items.
#[pyfunction]
#[pyo3(signature = (html, url = None))]
fn json_ld(py: Python<'_>, html: &Bound<'_, PyAny>, url: Option<&str>) -> PyResult<StructuredData> {
    let source = source_of(html, "json_ld")?;
    let data = if source.is_empty() {
        fh::StructuredData::empty()
    } else {
        let doc = parse_source(py, source, url);
        py.detach(|| doc.json_ld())
    };
    Ok(StructuredData::new(data))
}

/// The article of an HTML page; see Document.article(). None for an empty page and for a page without text.
#[pyfunction]
#[pyo3(signature = (html, url = None))]
fn article(
    py: Python<'_>,
    html: &Bound<'_, PyAny>,
    url: Option<&str>,
) -> PyResult<Option<ReadableArticle>> {
    let source = source_of(html, "article")?;
    if source.is_empty() {
        return Ok(None);
    }
    let doc = parse_source(py, source, url);
    Ok(py
        .detach(|| doc.article())
        .map(|a| ReadableArticle::new(py, a)))
}

/// Whether an HTML page probably has an article to take; see Document.is_probably_readable().
#[pyfunction]
#[pyo3(signature = (html, **kwargs), text_signature = "(html, *, min_content_length=140, min_score=20.0)")]
fn is_probably_readable(
    py: Python<'_>,
    html: &Bound<'_, PyAny>,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<bool> {
    let source = source_of(html, "is_probably_readable")?;
    let (length, score) = readable_args(kwargs)?;
    if source.is_empty() {
        return Ok(false);
    }
    let doc = parse_source(py, source, None);
    Ok(py.detach(|| readable(&doc, length, score)))
}

/// Decodes the character references of a text (CR LF and a lone CR become LF).
#[pyfunction]
fn decode_html(text: &str) -> String {
    fh::decode_html(text).into_owned()
}

/// The visible text of an HTML fragment.
#[pyfunction]
fn html_to_text(html: &str) -> String {
    fh::html_to_text(html)
}

/// The text of an HTML fragment with the visible line structure kept.
#[pyfunction]
fn html_to_text_line_breaks(html: &str) -> String {
    fh::html_to_text_line_breaks(html)
}

#[pymodule]
fn _fasthtmlparser(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add_function(wrap_pyfunction!(parse, m)?)?;
    m.add_function(wrap_pyfunction!(decode_html, m)?)?;
    m.add_function(wrap_pyfunction!(html_to_text, m)?)?;
    m.add_function(wrap_pyfunction!(html_to_text_line_breaks, m)?)?;
    m.add_function(wrap_pyfunction!(html_to_markdown, m)?)?;
    m.add_function(wrap_pyfunction!(sanitize_html, m)?)?;
    m.add_function(wrap_pyfunction!(json_ld, m)?)?;
    m.add_function(wrap_pyfunction!(article, m)?)?;
    m.add_function(wrap_pyfunction!(is_probably_readable, m)?)?;
    m.add_class::<Document>()?;
    m.add_class::<Node>()?;
    m.add_class::<Attribute>()?;
    m.add_class::<Form>()?;
    m.add_class::<StructuredData>()?;
    m.add_class::<StructuredDataError>()?;
    m.add_class::<StructuredItem>()?;
    m.add_class::<ReadableArticle>()?;
    type O = fh::SanitizeOptions;
    m.add("SANITIZE_ALLOWED_TAGS", frozenset(py, O::DEFAULT_TAGS)?)?;
    m.add(
        "SANITIZE_ALLOWED_ATTRIBUTES",
        frozenset(py, O::DEFAULT_ATTRIBUTES)?,
    )?;
    m.add(
        "SANITIZE_URL_ATTRIBUTES",
        frozenset(py, O::DEFAULT_URL_ATTRIBUTES)?,
    )?;
    m.add(
        "SANITIZE_ALLOWED_SCHEMES",
        frozenset(py, O::DEFAULT_SCHEMES)?,
    )?;
    m.add(
        "SANITIZE_ALLOWED_CSS_PROPERTIES",
        frozenset(py, O::DEFAULT_CSS_PROPERTIES)?,
    )?;
    m.add(
        "SANITIZE_REMOVED_WITH_CONTENT",
        frozenset(py, O::DEFAULT_REMOVED_WITH_CONTENT)?,
    )?;
    m.add_class::<CssQuery>()?;
    m.add_class::<XPathQuery>()?;
    m.add("CssSelectorError", py.get_type::<CssSelectorError>())?;
    m.add("XPathError", py.get_type::<XPathError>())?;
    Ok(())
}
