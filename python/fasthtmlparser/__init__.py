"""Fast HTML / XML parser for scraping with XPath 1.0 and CSS selectors.

A Python package over the Rust port of z3l.FastHtmlParser: a page becomes a flat list of tags that hold only
positions in the source; text, attributes and entities are read when they are asked for.

    >>> import fasthtmlparser as fh
    >>> doc = fh.parse('<ul><li class="a">one<li>two</ul>')
    >>> [li.text for li in doc.css("li")]
    ['one', 'two']
    >>> doc.xpath_value("count(//li)")
    '2'
"""

from ._enums import StructuredDataSource
from ._fasthtmlparser import (
    SANITIZE_ALLOWED_ATTRIBUTES,
    SANITIZE_ALLOWED_CSS_PROPERTIES,
    SANITIZE_ALLOWED_SCHEMES,
    SANITIZE_ALLOWED_TAGS,
    SANITIZE_REMOVED_WITH_CONTENT,
    SANITIZE_URL_ATTRIBUTES,
    Attribute,
    CssQuery,
    CssSelectorError,
    Document,
    Form,
    Node,
    ReadableArticle,
    StructuredData,
    StructuredDataError,
    StructuredItem,
    XPathError,
    XPathQuery,
    article,
    decode_html,
    html_to_markdown,
    html_to_text,
    html_to_text_line_breaks,
    is_probably_readable,
    json_ld,
    parse,
    sanitize_html,
)

__all__ = [
    "Attribute",
    "CssQuery",
    "CssSelectorError",
    "Document",
    "Form",
    "Node",
    "ReadableArticle",
    "XPathError",
    "XPathQuery",
    "article",
    "decode_html",
    "html_to_markdown",
    "html_to_text",
    "html_to_text_line_breaks",
    "is_probably_readable",
    "json_ld",
    "parse",
    "sanitize_html",
    "StructuredData",
    "StructuredDataError",
    "StructuredDataSource",
    "StructuredItem",
    "SANITIZE_ALLOWED_ATTRIBUTES",
    "SANITIZE_ALLOWED_CSS_PROPERTIES",
    "SANITIZE_ALLOWED_SCHEMES",
    "SANITIZE_ALLOWED_TAGS",
    "SANITIZE_REMOVED_WITH_CONTENT",
    "SANITIZE_URL_ATTRIBUTES",
]
