Results of `python bench/bench.py` (2026-11-17, AMD Ryzen 7 3800X, Windows 10, selectolax 1.0.2, lxml 6.1.3, parsel 1.12.1, beautifulsoup4 4.15.0).

Python 3.14.10, Windows, AMD64 Family 23 Model 113 Stepping 0, AuthenticAMD

| page | fasthtmlparser | selectolax (lexbor) | lxml | parsel (lxml) | BeautifulSoup (lxml) | BeautifulSoup (html.parser) |
|---|---:|---:|---:|---:|---:|---:|
| quotes, 11 KB | 18 μs | 96 μs | 502 μs | 511 μs | 4,293 μs | 5,168 μs |
| laptops, 38 KB | 52 μs | 337 μs | 1,519 μs | 1,575 μs | 11,225 μs | 15,080 μs |
| books, 51 KB | 65 μs | 413 μs | 1,413 μs | 1,499 μs | 16,476 μs | 17,183 μs |
| books x10, 510 KB | 624 μs | 3,838 μs | 14,825 μs | 14,530 μs | 13,614 μs | 179,453 μs |
| books without </li> </p> | 59 μs | 211 μs | 1,402 μs | 1,614 μs | 13,614 μs | 17,203 μs |

| scrape 20 books | time |
|---|---:|
| fasthtmlparser find | 150 μs |
| fasthtmlparser CSS | 127 μs |
| fasthtmlparser XPath | 230 μs |
| selectolax CSS | 554 μs |
| lxml XPath | 2,720 μs |
| parsel CSS | 2,454 μs |
| BeautifulSoup (lxml) CSS | 17,615 μs |

| scrape 10 quotes | time |
|---|---:|
| fasthtmlparser find | 74 μs |
| selectolax CSS | 247 μs |
| parsel CSS | 1,015 μs |
| BeautifulSoup (lxml) CSS | 5,744 μs |

## HTML -> Markdown

`python bench/bench_markdown.py`, Python 3.14.10, Windows, AMD64 Family 23 Model 113 Stepping 0, AuthenticAMD. Peak memory as tracemalloc sees it: not the Rust heap of fasthtmlparser and nh3, nor the C heap of lxml.

| HTML -> Markdown | fasthtmlparser | fasthtmlparser_pure | markdownify (BeautifulSoup, html.parser) | markdownify (BeautifulSoup, lxml) | html2text |
|---|---:|---:|---:|---:|---:|
| quotes, 11 KB | 69 μs | 2,811 μs (41x) | 9,052 μs (132x) | 7,834 μs (114x) | 4,981 μs (72x) |
| laptops, 38 KB | 143 μs | 4,944 μs (35x) | 24,711 μs (173x) | 19,963 μs (139x) | 12,358 μs (86x) |
| books, 51 KB | 208 μs | 7,329 μs (35x) | 29,343 μs (141x) | 25,326 μs (122x) | 18,499 μs (89x) |
| books x10, 510 KB | 2,231 μs | 75,033 μs (34x) | 296,250 μs (133x) | — (1) | 182,543 μs (82x) |

| peak memory | fasthtmlparser | fasthtmlparser_pure | markdownify (BeautifulSoup, html.parser) | markdownify (BeautifulSoup, lxml) | html2text |
|---|---:|---:|---:|---:|---:|
| quotes, 11 KB | 9 KB | 64 KB (7.3x) | 220 KB (25x) | 216 KB (25x) | 28 KB (3.2x) |
| laptops, 38 KB | 11 KB | 121 KB (11x) | 559 KB (49x) | 547 KB (48x) | 41 KB (3.6x) |
| books, 51 KB | 13 KB | 183 KB (14x) | 684 KB (51x) | 628 KB (47x) | 62 KB (4.6x) |
| books x10, 510 KB | 132 KB | 1,856 KB (14x) | 6,501 KB (49x) | — (1) | 578 KB (4.4x) |

## Sanitize

`python bench/bench_sanitize.py`, Python 3.14.10, Windows, AMD64 Family 23 Model 113 Stepping 0, AuthenticAMD. Peak memory as tracemalloc sees it: not the Rust heap of fasthtmlparser and nh3, nor the C heap of lxml.

| Sanitize | fasthtmlparser | fasthtmlparser_pure | nh3 (Rust ammonia) | bleach (html5lib) |
|---|---:|---:|---:|---:|
| comment, 1 KB | 12 μs | 243 μs (20x) | 108 μs (8.9x) | 1,311 μs (108x) |
| quotes, 11 KB | 78 μs | 2,145 μs (27x) | 519 μs (6.7x) | 10,492 μs (134x) |
| laptops, 38 KB | 174 μs | 5,576 μs (32x) | 1,351 μs (7.8x) | 25,215 μs (145x) |
| books, 51 KB | 203 μs | 6,586 μs (32x) | 1,542 μs (7.6x) | 30,519 μs (151x) |
| books x10, 510 KB | 2,181 μs | 65,796 μs (30x) | 15,913 μs (7.3x) | 303,828 μs (139x) |

| peak memory (tracemalloc) | fasthtmlparser | fasthtmlparser_pure | nh3 (Rust ammonia) | bleach (html5lib) |
|---|---:|---:|---:|---:|
| comment, 1 KB | 1 KB | 9 KB (17x) | 1 KB (1.5x) | 33 KB (63x) |
| quotes, 11 KB | 18 KB | 91 KB (5.1x) | 18 KB (1.0x) | 214 KB (12x) |
| laptops, 38 KB | 38 KB | 215 KB (5.7x) | 39 KB (1.0x) | 500 KB (13x) |
| books, 51 KB | 46 KB | 312 KB (6.9x) | 50 KB (1.1x) | 746 KB (16x) |
| books x10, 510 KB | 455 KB | 3,126 KB (6.9x) | 501 KB (1.1x) | 7,694 KB (17x) |

## JSON-LD

`python bench/bench_jsonld.py`, Python 3.14.10, Windows, AMD64 Family 23 Model 113 Stepping 0, AuthenticAMD. Peak memory as tracemalloc sees it: not the Rust heap of fasthtmlparser and nh3, nor the C heap of lxml.

| JSON-LD of a page | fasthtmlparser | fasthtmlparser_pure | extruct (JSON-LD) | BeautifulSoup + json |
|---|---:|---:|---:|---:|
| books product + JSON-LD, 10 KB | 25 μs | 420 μs (17x) | 329 μs (13x) | 2,477 μs (100x) |
| bbc, 374 KB | 233 μs | 6,122 μs (26x) | 6,617 μs (28x) | 28,624 μs (123x) |
| engadget, 341 KB | 280 μs | 7,421 μs (26x) | 6,618 μs (24x) | 46,031 μs (164x) |
| nike, 797 KB | 456 μs | 11,183 μs (25x) | 12,296 μs (27x) | 49,558 μs (109x) |
| wikipedia-jsonld, 172 KB | 260 μs | 7,153 μs (28x) | 5,632 μs (22x) | 38,286 μs (147x) |

| peak memory (tracemalloc) | fasthtmlparser | fasthtmlparser_pure | extruct (JSON-LD) | BeautifulSoup + json |
|---|---:|---:|---:|---:|
| books product + JSON-LD, 10 KB | 0 KB | 29 KB (96x) | 8 KB (28x) | 116 KB (379x) |
| bbc, 374 KB | 0 KB | 396 KB (2411x) | 12 KB (73x) | 2,462 KB (15004x) |
| engadget, 341 KB | 0 KB | 1,671 KB (7131x) | 41 KB (173x) | 2,296 KB (9795x) |
| nike, 797 KB | 0 KB | 2,333 KB (14219x) | 85 KB (518x) | 3,899 KB (23762x) |
| wikipedia-jsonld, 172 KB | 0 KB | 1,247 KB (7599x) | 9 KB (55x) | 2,131 KB (12987x) |

## Article (Readability)

`python bench/bench_article.py`, Python 3.14.10 (CPython), Windows, AMD64 Family 23 Model 113 Stepping 0, AuthenticAMD; 130 pages, 24.5 MB. Peak memory as tracemalloc sees it: not the Rust heap of fasthtmlparser and nh3, nor the C heap of lxml.

| Mozilla's 130 test pages | fasthtmlparser | fasthtmlparser_pure | readability-lxml | trafilatura | readabilipy (pure Python) |
|---|---:|---:|---:|---:|---:|
| all pages, total | 0.11 s | 2.49 s (22x) | 7.69 s (67x) | 4.54 s (39x) | 34.40 s (299x) |
| median page | 0.7 ms | 14.0 ms (20x) | 32.5 ms (46x) | 23.5 ms (33x) | 180.3 ms (253x) |
| largest page (yahoo-2, 1,592 KB) | 3 ms | 48 ms (16x) | 173 ms (57x) | 186 ms (61x) | 1,464 ms (479x) |
| Ars Technica, 54 KB | 0.5 ms | 8.5 ms (19x) | 23.7 ms (52x) | 13.6 ms (30x) | 121.9 ms (266x) |
| Medium, 116 KB | 0.8 ms | 14.1 ms (18x) | 34.5 ms (43x) | 24.7 ms (31x) | 255.1 ms (321x) |
| Wikipedia, 238 KB | 3.5 ms | 83.2 ms (23x) | 213.1 ms (60x) | 152.6 ms (43x) | 660.4 ms (186x) |
| New York Times, 301 KB | 1.6 ms | 28.2 ms (17x) | 51.8 ms (32x) | 45.8 ms (28x) | 488.6 ms (300x) |
| The Guardian, 1,133 KB | 1.5 ms | 23.0 ms (15x) | 167.4 ms (111x) | 39.4 ms (26x) | 363.6 ms (242x) |

| peak memory (tracemalloc) | fasthtmlparser | fasthtmlparser_pure | readability-lxml | trafilatura | readabilipy (pure Python) |
|---|---:|---:|---:|---:|---:|
| median page | 13 KB | 518 KB (40x) | 154 KB (12x) | 517 KB (40x) | 1,474 KB (113x) |
| largest page (yahoo-2) | 11 KB | 1,563 KB (139x) | 1,598 KB (142x) | 7,975 KB (710x) | 13,473 KB (1200x) |
| Ars Technica | 17 KB | 322 KB (19x) | 58 KB (3.5x) | 285 KB (17x) | 783 KB (47x) |
| Medium | 78 KB | 647 KB (8.3x) | 216 KB (2.8x) | 598 KB (7.7x) | 1,460 KB (19x) |
| Wikipedia | 235 KB | 2,475 KB (11x) | 764 KB (3.3x) | 1,205 KB (5.1x) | 4,010 KB (17x) |
| New York Times | 16 KB | 1,251 KB (80x) | 308 KB (20x) | 1,520 KB (97x) | 3,977 KB (255x) |
| The Guardian | 48 KB | 844 KB (18x) | 1,805 KB (38x) | 5,684 KB (118x) | 7,669 KB (160x) |
