"""The enums of the package (the compiled module gives their members)."""

import enum


class StructuredDataSource(enum.Enum):
    """Where on the page a StructuredItem was written. Every source gives its items in the form of JSON-LD; this
    version reads JSON-LD, microdata and Open Graph come later with calls of their own."""

    JSON_LD = "JsonLd"
    MICRODATA = "Microdata"
    OPEN_GRAPH = "OpenGraph"
