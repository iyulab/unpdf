# Changelog

## 0.71.1 — 2027-01-02

### Fixed

- **A damaged or hostile cross-reference stream no longer keeps the parser busy without end.** A negative width in `/W` was taken for a
  field of almost 2^64 bytes, and a file of a few kilobytes never finished. A width below 0 or over 8 bytes now makes the stream
  unreadable, and the objects are found by scanning the file, as with any other damaged cross-reference section. 0.71.0 and earlier are
  affected.
- Object numbers and offsets that do not fit, in a cross-reference section or an object stream, are an error or an absent object instead of
  wrapping round to another one.

## 0.71.0 — 2027-01-02

### Added

- **`omit_unseen_text` leaves out the text a viewer does not show**: what `unseen_text` lists is taken out before lines, paragraphs and
  tables are made, so that an old sentence in the color of the page no longer runs into the title set over it. The list stays. Off by
  default. In Rust `ParseOptions::with_omit_unseen_text`, in Python, JSON and the C ABI `omit_unseen_text`, in C# `OmitUnseenText`, in
  WebAssembly `withOmitUnseenText`, on the command line `--omit-unseen-text`.
- **`unseen_text` tells the text layer of an image**: `image_layer` is set on text over an image nearly all of whose text is unseen.
  `omit_unseen_text` keeps it, as it keeps the layer of a scan: what it says is seen, in the image.

### Changed

- `UnseenText` has a new field, `image_layer`, and `PageStreamOptions` a new field, `omit_unseen_text`.

### Fixed

- **A table set sideways on an upright page is read the way it runs.** A table too wide for the page, turned a quarter by its text
  matrix while the page keeps `/Rotate 0`, came out in pieces with its rows for columns. Such text is now read from the page turned to
  stand it upright, with its rules, and put where it stands on the page. Labels of a chart and notes in a margin stay as they were.
- **A table ruled across whose rows are figures is a table where its header names the columns.** With few words in its rows it was
  taken for the values of a chart, and read down its columns.
- **A table ruled across is written once.** Groups of its rows ruled off one by one, and the columns under a header that spans some of
  them, came out a second time as tables of their own.
- **Tables between two long rules of a page are tables of their own.** The rules were taken for one table that held them all, with columns
  that fit none.
- **The names over a table without column rules are in its header.** The name of a group of columns, centred over them, starts where no
  column does, and was left outside as a line of text; so were years over columns whose first has no name, and names over a line that
  opens the rows (`Revenues:`). A name that wraps is one cell, and a name that stands alone between several columns spans them all.
- **JPEGs whose markers disagree about their colors are drawn by their last Adobe marker.** Three components named R, G and B but marked
  YCbCr, and a marker behind a short APP0, left the image out and counted it among the gaps.
- **A label standing on a box is not a table.** The corner beside the label, which nothing is drawn round, came out as an empty cell.
- **Cards side by side under a title are read card by card.** A title close over the cards hid the space between them, and their lines
  came out across the page; the headings of the cards came out as a table of two or three rows.
- **Text set in the middle one of three ruled columns is text.** Where the columns beside it hold nothing they are its margins, not
  cells. A mark in one of them makes the columns a table again.
- **A list that ends with its page is closed there in the whole document too.** 0.70.0 closed it only in the output written page by
  page; in the other the line that opens the next page, a running head say, was still read as part of the last item.
- **A box filled in the color of all that is under it draws no edges where it stands alone.** White text boxes here and there on the
  bare page, which nobody sees, were taken for the cells of a table. White cells that adjoin and line up still make one.
- **A name that wraps beside its value is one row.** In a list of names and short values (`Document number`, `QA-25`) the second line of a
  name was a row without a value, or stood above and below the value set level with the middle of the two. A name whose words are
  drawn apart (`Keep for`) no longer makes a column of its own, or parts all the names from their values.
- **Three names beside their values over a heading are read line by line**, not the names first and the values after the heading.
- **The same sentence on line after line stays whole.** Where its word spaces stood one under the other, one of them could be taken for
  the space between two columns.
- **With `keep_unconfirmed_page_numbers` the last value of a table is kept on a page whose neighbors end with values too.** Two of them that
  count on by chance (`5`, `2`, `5`, `4`, `3`) passed for page numbers. Now three pages in a row count on, or no page near has another
  number in that place.
- **`❶-1.` at the start of a line keeps its `❶`.** The enclosed number was taken for a bullet, which left `-1.`.

## 0.70.0 — 2027-01-02

### Fixed

- **`MIN`, `TYP` and `MAX` of a data sheet are columns of their own** where no rule parts them. A line with one limit gave `95`, and one
  with two `82 95`, with nothing to say which they were. Other columns of figures under a line of names are told apart the same way.
- **A drop capital opens the word it was set for.** The large first letter of a text that hangs beside two lines or more came out on
  its own inside a later line (`ndia … I the way`); it now joins the line its top stands at (`India … the way`).
- **An aside in a narrow column beside the text is read on its own.** Where it took less than three tenths of the page's text its lines
  came out between those of the text.
- **The notes at the foot of a column are read after the text of the columns**, not between a sentence and its end at the head of the
  next column.
- **A paragraph that runs over the foot of a column into the next is one paragraph**, as one that runs over a page already was: where
  the last line of the column ends no sentence and the next column opens with a small letter, or, in Korean, Chinese and Japanese,
  under a full line. The space some writers end a line with is no longer doubled at such a seam, between pages too.
- **The names of a table's columns that wrap are one row each** also where names of groups stand over them, and a column or a line with
  nothing in it, the strip between two frames among them, is no part of the table.
- **Text in a frame is not a table where the frame is drawn as several boxes**, a heading on a ribbon over a box say: it is read as the
  headings, lists and paragraphs it is.
- **A list that ends with its page is closed there.** The paragraph that opens the next page was read as part of its last item.
- **With the HTML option for tables (`table_fallback` `html`) a table whose header has several rows is an HTML table too**, each
  row of it in the `<thead>`: Markdown has one header row, and the others read as the first rows of the body.
- **The name of a group of columns spans its columns where no rule parts them** (`2024` over `Units` and `Price`), told by the rule
  under the name or by its place over the middle of them: in JSON, in the HTML tables and in the document model.
- **A header above the first rule of a table comes with all its lines**: names of columns that wrap and names of groups over them. Only
  the line nearest the rule did, so `Attained` over `Age` gave `Age`.
- **The title in the first row of a table no longer takes the place of its header.** The names of the columns under it are header rows
  too, also where they hold numbers (`P1`) or count (`12 | 24 | 36`).
- **The first entry of a table is not part of its header** where it starts with the number of its line, or has a word over a column of
  figures that a row below has too (`standard` over `515A` and `standard`).
- **The last row of a table is no longer written a second time as the header of the table under it.**
- **An empty line in a cell no longer cuts an HTML table short.** In Markdown a blank line ends a block of HTML, so the rest of the
  table was read as text.
- **Titles and what only looks like one are told apart better.** A title wrapped over two or three lines is one heading also where
  each line opens with a capital, in large type or as a numbered title in bold. A title a step above the text is found where it is
  centred over it. The name of a table or a figure, its second line included, and the head of a page set at both edges
  (`Annual Report        Chapter 3`) are no headings, whatever their size.
- **Tables without rules before and after a ruled one are two tables, read where they stand.** They came out as one after the ruled
  table, whose header took the last row of the first.
- **Names with short values beside them (`Date  3 May`) are a table of two columns** from four rows on. Where the values stood close to
  the names, all the names came first and the values after them.
- **A superscript set at five sixths of the text, as browsers set it, stays with its word**: `24 m2` at the foot of a table was `24 m`
  with the `2` in a row of its own.
- **Two columns of justified text with a quotation mark hung out of them are not a table** either.
- **`keep_unconfirmed_page_numbers` keeps a value that equals the place of its page**: `Total  2` on the last line of the second page,
  where no other page has a number that counts on to it.

## 0.69.1 — 2027-01-01

### Fixed

- **A listing with numbered lines beside a column of text stays out of it** (#54, since 0.68.0): where a line of the text ended early,
  the numbers of the listing in the next column were taken for the page numbers of a contents list, and the two columns were read
  across.
- **Two columns of justified text are not a table** (since 0.69.0). Where paragraphs open further in, the lines of the second column
  share a right edge and not a left one, as the cells of a column set flush right do.
- **A ruled row whose cells all wrap is one row also where a line opens with a short word.** The space before the word is now counted
  in the room it did not find.

## 0.69.0 — 2026-12-30

### Added

- **`keep_unconfirmed_page_numbers`**: keep a number at the top or foot of a page, with text on its line, that no other page of
  the document confirms as a page number. `Total  1250` on the last line of a one-page invoice is set as `Annual Report  17` is, and
  only other pages tell them apart. Off by default; in Rust `ParseOptions::with_unconfirmed_page_numbers`, in .NET
  `KeepUnconfirmedPageNumbers`, in WebAssembly `withUnconfirmedPageNumbers`, on the command line `--keep-unconfirmed-page-numbers`.
- **`PdfBackend::visit_page_images`** hands a page's images on one at a time.

### Changed

- **A listing with numbered lines that a page break runs through is one block of code** in Markdown and text of the whole
  document, from every binding and the command line. Each page keeps its half, the second set in as far as it stands under the
  first, and `continues_previous` of its page has a new value, `"code"`. With page markers on the halves stay apart.

### Fixed

- **Images take far less memory with `extract_resources`.** Every PNG kept as much memory as its image has pixels, and the images
  of several pages were held decoded side by side. A 3 MB document with 14 plots of 6,000 pixels by 2,000 took 1.2 GB at its
  peak, and takes 0.12 GB. An image is now written out row by row, and the pages wait for one another where their images
  would come to more than 64 MB of samples.
- **Letter-spaced text is words.** Text with `letter-spacing` of a tenth of an em or more, as browsers print it, places each letter by
  itself with the same room after it, and the room was read as spaces: `Whe n th e f i r e`. Wider yet, the words of two
  lines were taken for columns and read down.
- **A ruled row whose cells all wrap over three lines or more is one row.** With text in every column on every line it was taken
  for rows without rules between them, and a cell's sentence was spread over several.
- **The last line of a one-page document keeps its number** where it is set as the lines over it are: in the font and size of the
  body, close under it. A total was taken for a page number unless its line stood exactly as far down as the one before.
- **A word broken at the end of a line is joined whichever hyphen the font has.** Fonts name their hyphen `-`, U+2010 or
  U+2011, and only the first was known: `applica‑ tion` came out in two pieces. The others now also mark list items, page numbers
  and negative figures as `-` does.
- **A listing with numbered lines is a block of code, without the numbers.** The numbers and the lines came out as two columns
  of a table, or ran together in a paragraph (`1 make 2 make install`), and the title under a listing could end up in the
  table with it. A listing whose lines are numbered in the text's face is now taken whole, its empty lines, indentation and
  columns as printed. A line too long for the page goes on in the next, as on the page.
- **Code in a box is no table of one column**, each line of it on a band of shade of its own or not.
- **A keyword in bold on a line of its own among lines of code is no heading.**
- **A bold title one size above the text is a section's, at its own level.** LaTeX sets the titles of lower sections 12 points
  over 11: they had the level of those in the text's own size, or stayed bold paragraphs where a list, code or the title of
  their first part was right under them. They are now one level above, and never level 1.
- **A bold question over plain text is a heading**, as in a list of frequent ones.
- **A table without rules may have any number of columns.** Nine columns or more were written as lines of text, however well
  the rows filled them. A wide table is now told by its rows filling the columns and by the cells of a column beginning, ending or
  having their middle at one place, which the words of a line do not.
- **Figures side by side under one ruled heading are columns of their own.** Where the rules part the groups of a table and not the
  columns in them -- `Min`, `Typ` and `Max` under each part's name -- the figures of a line were one cell, `2.7 3 3.4`.
- **Figures set flush right have their columns in a table without rules too**, and in a ruled one a few lines of another make
  over them -- years, group names -- do not hide them.
- **Cells spread over a row by word spacing are cells.** Some producers draw a row as one string and set its columns apart with
  `Tw`, several ems to a space; it was one cell, or one line of text. Figures about half an em apart in one `TJ` are
  columns as well, each digit a string of its own or not, and so are pieces spread by a `Tc` of more than two ems.
- **Lines of a ruled row that each give a figure are rows**: `1 - 10` over `11 - 100` beside `$2.65` over `$2.70`. Rows without a
  rule between them were told only in tables of three columns and three lines or more; the others ran together in one cell.
- **A triangle of figures has its columns and rows.** In a loss development table each row stops short of the one above, and
  with most places empty its figures were left in one cell.
- **A sign or bracket in a font of its own begins no column.** `−` and `0.04` in two fonts were two cells of a table without
  rules, and the pieces of formulas lined up into tables that are not there.
- **A list whose second column is centred or set flush right is a table.** Columns were found by where their text begins, and the
  text of such a column begins at no common place: a list of companies and where each is registered came out as one paragraph.
- **The names of columns set over several lines are one row.** In a table without rules each line of its header was a row:
  `Price` over `Paid Per` over `Share`. The lines are now joined, unless one of them names a group of columns.
- **`header_rows` says how many rows head a table.** It was 1 whatever the table. It now counts a title over the whole table, the
  names of groups of columns and the names under them, in JSON and in HTML tables (`<thead>`). A Markdown table has one heading row, as before;
  one with `header_rows` above 1 had a second delimiter row among its cells.

## 0.68.0 — 2026-12-30

### Added

- **`continues_previous` on a page**: the page opens in the middle of the paragraph the page before ends with -- `"paragraph"` between two words,
  `"word"` inside one, as Korean, Chinese and Japanese lines may break. `Page::join_to` gives what stands between the two, and
  `BlockRenderer::render_page` and `finish` write pages one by one as `to_markdown` writes the document.

### Changed

- **A paragraph a page break runs through is one paragraph** in Markdown and text of the whole document, from every binding and the command
  line. It was two, the second starting in the middle of a sentence. Each page keeps its half, and with page markers on they
  stay apart.

### Fixed

- **More Korean words cut by the end of a line are one word.** Where a line had no room for the next syllable and the next
  line starts with what ends words and is hardly ever one (`적으로`, `도록`, `려`, `혔다.`), the two halves join, in table cells as
  in paragraphs. On text the list was not drawn from, 3 in 1,000 joins were wrong at most.
- **The page number under text that ends early is left out.** A web page printed with the breaks it asks for, as annual
  reports filed online are, ends each page where its text ends, with the number right under it and far above the bottom
  margin. A number that is all of a page's last line now goes, `F-12` as well as `12`, when the pages near it end with the
  numbers before and after it at the same place across the page.
- **A table or a contents list drawn letter by letter reads across.** Browsers print text so at sizes that are no whole number
  of pixels, 11 points for one. No letter is a name or a figure by itself, so the names came out as one column and the figures as
  another. A long name in one row no longer splits the table either.
- **A title a little larger than its text is not its first words.** Half a point of size, with no space between the two, was too
  little to tell them apart, and the title and the first line became one paragraph while the rest of the sentence went to the next. A
  first line that is indented no longer hides the title over it.
- **An indented first line opens a paragraph.** Where the line above it had room for more and the line below is back at the edge,
  it is the start of a paragraph and no line of the one above, also where nothing but the indent says so. Under a numbered title
  (`1) Subjects`) it was read as the title's own second line, and the sentence broke off where the indent ended.
- **The numbers of notes in a second column are not the page numbers of the notes beside them.** `32` went to the end of the
  line of the first column level with it.

## 0.67.0 — 2026-12-28

### Added

- **What the output leaves out, in one list**: `Document::omissions()`, `unpdf_omissions` in C, `get_omissions()` in Python, `GetOmissions()` in C#
  and `omissions()` in JavaScript. An entry says why (`hidden`, `out_of_view`, `page_furniture`, `unreadable`, `damaged`, `unsupported`), how much, whether it was `lost` -- the document
  shows it and it could not be read -- and which option decides it. `unpdf`, `undoc` and `unhwp` report it in one shape.

### Fixed

- **A table without rules whose cells wrap is read by its rows.** Where every cell is centred in the height of its row, no
  two cells need start on one line, and each line became a row. Under a row of column names, lines that keep to those
  columns are now joined into the row the space above and below them sets apart.
- **The last line of the paragraph above a table is not its first row.** Where the paragraph was as wide as the table, its
  short last line was read as a row, and could join two columns under it.
- **More titles are headings**: a bold line right over a table, a numbered title over a table, also where each section
  holds nothing else, `Chapter 1` right above its first article (`제1장` over `제1조`), and a title over text
  whose line ends in a number. A caption (`Table 2 ...`, `Figure 3 ...`) or a table's row of column names is no heading.
- **Paragraphs of one line each stay apart**: evenly spaced lines that all close a sentence and stop short of the column,
  the lines of a letter's head (`To: ...`, `Subject: ...`), a source line under a note, and a line set back to the left of
  a list item's text.
- **A page number whose dashes stand apart from it is left out.** Where `-`, `1` and `-` are drawn half an em or more from
  each other, `- 1 -` stayed in the text, often at the start of the next page's sentence.
- **A small table of names and figures reads across whatever its figures do.** On a page that holds little else, figures
  that go up one by one (`640`, `641`, `642`) or are all alike came after all the names, as if they were a second column.

## 0.66.0 — 2026-12-27

### Added

- **Render options in the WebAssembly package**: `PdfDocument.toMarkdownWithOptions(opts)` takes a `RenderOptions` with
  `withPageMarkers`, `withTableFallback`, `withFrontmatter`, `withMaxHeadingLevel`, `withLineBreaks` and `withCleanup`.
  `withPageMarkers(true)` writes `<!-- page N -->` before each page (#53). `toMarkdown()` is as it was.

### Changed

- A part of a section set in the size of the section's own title is one heading level below it: `2.1` under `2.`.

### Fixed

- **A section's title right over that of its first part is a heading.** `2. Preparation` directly above
  `2.1 Degreasing` was joined with it into one paragraph, or neither was a heading. So was a numbered title right over a
  numbered list. `2.1`, `2.2` in the size and weight of the text are headings where they go on from the title above them.
- **A paragraph whose full stop is drawn by itself stays whole.** Where a font draws each character as a run of its own,
  a narrow full stop left what looked like a gap between two columns, and the lines were read half by half.
- **A page number in the side margin stays out of the sentence beside it** where a chart in the next column has a tick, in
  smaller type, at the same height.
- **A figure's number and its title stay on one line** where the space between them is over the one between a drawing's
  labels and its boxes: `FIGURE 1-2:` came first, then the labels, then `BLOCK DIAGRAM`.
- **Two rows of a table without rules read across.** Where only the first or the last two rows of such a table stand on a
  page, its names at one edge and its figures at the other were taken for two columns: `Item  Part A` came before
  `Amount  558`. Two lines a gap much wider than one of their ends divides are now read as lines. So are two rows of a
  statement's figures whose names are set apart from them: the figures of a row stay together.

## 0.65.0 — 2026-12-26

### Added

- **A page lists the page numbers it leaves out**: `Page::omitted_page_numbers`, `omitted_page_numbers` in the page
  statistics of the C ABI, C# and Python and in the JSON. Each has the number as the page writes it, `text`, and what
  else its line says, `line`, which stays in the page: a running head, or the label of a value taken for a page number.

### Changed

- `Page` has a new field, `omitted_page_numbers`. A `Page` built field by field needs it.

### Fixed

- **A value beside its label is no page number.** `Total  840` as the first line of a page, the last row of a table that
  began on the page before, and `Total  1740` as the last line of one lost their number. A number with other words on its
  line is now left out only where it is the page's place in the document or counts on from the numbers of the pages near
  it, at their height. In a document of one page a line at the foot, set and spaced as the two over it are, keeps its
  number; one set apart from them is still read as a running foot. A number alone on its line is left out as before.
- **A number at the end of a line of the text block is not in the margin beside it**, however short the page's other
  lines are.
- **A running head's number over a table's column of figures is left out** where the pages near it count on to it. It was
  taken for a figure of the table.
- **A table without rules keeps its amounts when sums or a list stand under it.** Sums fill two cells of a row and the
  items of a list none of the table's, and counted among its rows they made the whole of it no table: its rows ran
  together in one paragraph, and its last column came after everything else on the page. Such rows no longer speak
  against the rows above them.
- **The labels over such a table and the sums under it are rows of it.** Labels centred over their columns begin at none
  of them, and were left out as a line of text; the names of the sums and the sums themselves were read as two columns.
  A line right above the table with one label over each column is now its header, and a line right under it that holds a
  name and a figure flush with the last column's figures is its last row.

## 0.64.2 — 2026-12-26

### Fixed

- **The figure of a table's row is no page number.** Where a table runs over the end of a page, a figure of digits alone
  in the last row -- `Total  1250` -- or in the first row of the next page was removed as the page's number, and so
  were the numbers of a short contents list. A figure in line with those of the rows beside it now stays, as does one
  in the only row under a table's head, and where a page's own number stands at the edge nothing above it is taken for
  another. A line by itself of a few words and a number is still read as a running foot: the page does not tell the two
  apart.

## 0.64.1 — 2026-12-25

### Fixed

- **An address broken after a hyphen of its own keeps the hyphen**: `https://example.org/off-` over `by-one.html` came out
  as `https://example.org/offby-one.html`. A word divided at a line's end is joined as before. An address the
  typesetter hyphenated now keeps that hyphen; the page does not tell the two apart, a link's target does.
- **An entry of a contents page without a leader stands alone among entries with one.** A part's title and its page
  number were joined with the section below them when only the sections have dots, or when two parts start on one page.

## 0.64.0 — 2026-12-25

### Added

- **`TextSpan::is_annotation`** says that an annotation shows the run -- a filled form field, a text box, a stamp -- and
  not the page's own content. Code that builds a `TextSpan` by its fields has one more to give; `TextSpan::new` is
  unchanged.

### Fixed

- **What is filled in or stamped on a page is no heading.** The value of a form field set larger than the page's text,
  or a stamp in bold capitals, came out as a title, and what followed stood under it. It also had a say in what the
  body's size is, and in the size of the line it stands on: a small label beside a large value was a heading too.
  The text itself is unchanged; beside a field its lines can divide into paragraphs where they did not.

## 0.63.0 — 2026-12-25

About one document in three comes out with different Markdown: nearly always where `*` and `**` stand, from the
two entries on emphasis below. The text itself changes where a word divided at a line's end is joined.

### Changed

- **A page is read without holding its drawing operators.** Text, lines, pictures and the rendered page are taken from
  the content stream as it is decoded, so what a page costs follows its size and not the number of its operators. On
  pages of a railway drawing with 12–15 MB of content each, the peak of the process fell from 142–179 MB to 47 MB.
  What is read and drawn is unchanged.
- **WebAssembly: `withPages(from, to)` throws on a number that is no page number** -- a fraction, a negative number,
  `NaN`, or one past 4294967295. JavaScript turned `4294967297` and `1.5` into 1, and other pages were read.
- **The JSON says the font of every run of text**: `font_name` and `font_size` were always `null`, and now hold the
  font's name without its subset tag and its size in points -- in paragraphs, headings, list items and table cells.
  A word in another font is a run of its own, so there are more runs (the output grew by 45% over 321 documents).
  Markdown and plain text are unchanged.

### Fixed

- **`Page 8 of 13` is left out like any page number**, and `page 3 / 4`, `Seite 2 von 9` and the same in French,
  Spanish and Italian. `Page 8` and `8 of 13` were, the two together not. One drawn a word at a time is left out
  whole where it stands alone in the page's margin.
- **The bold and italic text faces of Computer Modern are read as such by their names** (`CMBX12`, `CMTI10`,
  `SFBX1000`). Where a program had rewritten a document's fonts, nothing else said it: about half of the bold and
  italic text of such papers came out plain, and section titles in the body's size were not headings.
- **Emphasis that runs over the end of a line is one**, `*of the ring*` and not `*of the* *ring*`; a word divided at the
  end of such a line is joined again, as in plain text (`*con- sequence*`).
- **On a contents page, a section's number and title with its page number is no heading** when set in bold.
- **A title in bold capitals wrapped after a long line is one heading.** Its first line and the short rest below were
  judged each by its own length, and came out as two headings, or as a heading and a paragraph.
- **A ruled table keeps a column that has text in few of its rows**, where one row, such as the totals, fills every
  column and no row crosses the gaps between them. A table of marks lost most of its columns, and a unit or a rate
  stood in its neighbor's cell.

### Documentation

- **A page with no text and no image operator is not called blank any more.** The guides and the API comments said it
  was; one whose letters are drawn as outlines, or that holds a drawing, has neither. It is blank when
  `fill_op_count` and `stroke_op_count` are 0 as well.

## 0.62.1 — 2026-12-25

### Fixed

- **The line over the last table of a page is read before it where the table does not reach that far.** The unit of a
  table narrower than the text, set at the right margin, came after the table when nothing stood below it.
- **A title over a ruled table is no row of the table under that one.** Where it stood over that table's columns it
  became its first row, and the two tables changed places.
- **The lines of a paragraph set with wide leading stay together beside small text set close.** How far apart lines
  are was measured by the notes on the page too, and each line became a paragraph.
- **Where a document says what its glyphs stand for (`/ActualText`), that is the text.** Browsers write it around every
  cluster a font has no single character for, and it was not read: Hindi, Bengali, Tamil, Thai and Urdu pages printed
  from a browser lost vowel signs and letters or had them out of order. Numbers set in figures the font does not map
  are there as well (`200 psi` was read as `00 psi`), and small capitals have the case they were written in. A
  replacement that shows nothing, as for a hyphen at a line's end, changes nothing.
- The operands of a marked-content operator that carries a property list were misread, its first key taken for a
  hexadecimal string.

## 0.62.0 — 2026-12-25

### Added

- **What annotations show is read as text of the page.** The value in a filled form field, a text box and a stamp stand
  where a viewer paints them, so `Name:` is followed by the name filled in. They were in no page's text before, though
  rendering a page showed them. Hidden annotations, those only printed, and appearances without text are left out, and
  an annotation changes neither what kind of page it is on nor its tables. An annotation that stores no appearance has
  no text to read.

### Changed

- **A page with a drawing takes about half the memory to read.** Its operators were held twice, each with its name
  and numbers in allocations of their own: a page of 300,000 curves took 216 MB and takes 111 MB now.
- `ContentOp::operator` is a `Cow<'static, str>` and `ContentOp::operands` an `Arc<[PdfValue]>` (Rust, for those who
  read content streams themselves). Compare with `&*op.operator`; `ContentOp::new` takes what it took.

### Fixed

- **The entries of a contents list without dotted leaders are lines of their own, each with its page number.** They ran
  together into one paragraph, or the numbers came out as a list apart from the titles; of a list of two entries at the
  right edge of the page the numbers were left out. Numbers of the pages before the first (`vii`) count too. The line
  numbers in the margin of a manuscript are told apart, and its sentences stay whole.
- **A bold title under a table is a heading again when the table's column heads are bold.** With the table taken out of
  the text, the heads left above it were read as the line right above the title, and two bold lines in a row are no
  heading.
- **A form field stored apart from the places it is shown at has its value.** Its type, flags, value and default value
  hold for what is under it, and it is listed once instead of once for each place, without a value.
- **A check mark of ZapfDingbats is a check mark** where the font names a Latin encoding it cannot have, as form fields
  often do: it was read as `3` or `4`. The same goes for Symbol.
- A damaged form whose fields lead back to themselves no longer ends the process.

## 0.61.1 — 2026-12-24

### Fixed

- **A label standing beside a paragraph no longer cuts its sentences.** The name of a part in a picture, set level with a
  line of the paragraph next to it, was read between two of that paragraph's lines since 0.60.0 when only one or two
  labels stood there, and in earlier versions when lines as wide as the page stood above or below. The paragraph is read
  whole now and the label apart from it. A line at the right edge of a one-column page is still read where it stands, and
  the page numbers of a contents list with their titles.
- **The last digits of an amount or a telephone number are kept.** Where a line is drawn in pieces, digits that lay in
  the side margin or near the top or bottom edge by themselves were taken for the page number and left out: `1,250,000`
  could end at `1,250,`, and a running head lose its year. Only a number that stands apart from the rest of its line is
  a page number now, and one drawn a digit at a time is recognised. A running head or foot that lost its digits before
  comes out whole.
- **The unit or date over the right end of a table stays with its table.** With two such lines on a page both were read
  together, away from the tables, as if they were letters stacked down the margin.
- **Entries of a contents page set as headings are separate headings.** Two in a row came out as one,
  `1 Introduction 3 2 Architecture 3`.

## 0.61.0 — 2026-12-24

### Added

- **An image block says where the page paints the image.** `placements` lists the box of each paint -- `x`, `y`,
  `width` and `height` in points from the lower left corner of the page as shown, less what clipping hides -- so a
  picture can be cut out of a rendered page or matched with the text around it.
- **`keep_text_spans` keeps the positioned text of a page together with its blocks** (Rust). `Page::text_spans` holds the
  runs the blocks are built from, measured from the same corner as an image's `placements`, so highlighting a search
  result no longer takes reading each page a second time. Off by default, on `ParseOptions` and `PageStreamOptions`, and
  never part of the JSON (#51).

### Changed

- **A page without a table is read once, not twice**, which makes converting most documents faster. The output is the
  same.
- **An image block's `width` and `height` are `pixel_width` and `pixel_height`**, which is what they held, and its `x`
  and `y`, which were always null, are gone. To upgrade, read the size in pixels under the new names, and the place on
  the page from `placements`. `Block::image_with_size` is removed.

### Fixed

- **A table whose cells are centred is a table, without rules too.** The figures of a row whose name takes two lines
  stand between those lines, and centred cells share neither a left nor a right edge, so it came out as loose lines and
  headings.
- **Fewer lines of text and formulas are read as tables.** The word spaces of a line stretched to its measure, and a gap
  that holds a formula's sub- or superscripts, no longer part columns.
- **Arabic, Persian and Hebrew words come out whole.** A glyph that stands for several letters (lam-alef, a letter with
  its vowel sign) gave them backwards, `عىل` for `على`; the dots and vowel signs that Word draws as glyphs of their own
  made a line of their own; and the letters that Arabic and Persian share with other languages were named as those
  languages': `ی` for the Arabic `ي`, `ھ` for `ه`. The first two and the Arabic letters are by DarkSorrow (#52, #49, #50).

## 0.60.0 — 2026-12-24

### Added

- **`fallback_fonts` paints text whose font is not in the file.** A rendered page left out Korean, Chinese and Japanese
  text set in a font the PDF only names. Give the renderer fonts of your own (`RasterOptions::fallback_fonts`,
  `RenderPageOptions.FallbackFonts`, `render_page(fallback_fonts=...)`) and each character is painted with the first that
  has it, and counted in `substituted_text_runs`. Fonts installed on the machine are not looked for, so a page renders
  the same everywhere; text nothing can show is still counted in `gaps.text_runs`.
- **`stroke_op_count`** in a page's statistics counts the paths it strokes, next to `fill_op_count`: a chart or a diagram
  drawn in lines otherwise reads as a page of text.
- **Linux on arm64 and Windows on arm64.** The NuGet and PyPI packages carry native libraries for `linux-arm64`,
  `linux-musl-arm64` and `win-arm64` -- the first is what a container on an Apple Silicon machine runs, where loading
  the library failed -- and each release has a command-line binary and a C-ABI library for them. The Linux (glibc)
  library asks for glibc 2.35, as the x64 one does.
- **`include_hidden_layers`** reads the layers a document leaves off, and a page's `hidden_layer_text_chars` counts the
  text left out for being in one -- in every binding, and as `--include-hidden-layers` on the command line.
- **`unseen_text` lists the text of a page that nobody sees, with why**: drawn in an invisible mode, transparent, at most
  1 point high, in the color of a plain background, or painted over with a box. It stays in the output, for the caller to judge; a scan's OCR
  layer is not listed, and text over an image, a shading or a pattern is not judged.
- **Text read with damaged font data is reported.** Where the `/ToUnicode`, `/Encoding` CMap or font program that a
  font's text comes from is cut short, fails its checksum or does not decode, a page's `damaged_fonts` names the font and
  the document's `damaged_font_pages` counts the page -- in every binding, in `warning_message()` and in `unpdf info`.
  The text came out wrong with nothing to say so.

### Changed

- **Layers (optional content) the document leaves off are left out.** Their text, images and ruling lines were read as
  part of the page, and drawn on a rendered one, although a viewer does not show them when it opens the file. The
  default configuration decides (ISO 32000-1 §8.11): its group states, `/AS` usage for viewing, membership dictionaries
  and visibility expressions; marked content, Form XObjects, images and annotations follow it.

### Fixed

- **A rendered image keeps the detail of its mask.** A soft mask was reduced to the size of its image, so text drawn as
  a fine mask over a few pixels of color came out as a plain bar. The image is enlarged to the mask instead.
- **An image's `/Mask` stencil is applied** when a page is rendered. It was ignored, and the hidden part of the image was
  painted, with nothing in `gaps`.
- **Text in an embedded font under a CMap other than `Identity-H` is rendered** -- `KSCms-UHC-H`, `UniJIS-UTF16-H`, or one
  in the file. It was left out and counted in `gaps.text_runs`.
- **A space in a font without `/ToUnicode` is no longer a gap.** A rendered page that showed all its text reported
  `gaps.text_runs` for each run with a space in it, because the space has no outline and its character is not known. A
  glyph the font itself leaves empty is now taken as blank.
- **Tables without rules whose columns are narrow or close together.** Columns had to start 20 points apart, and rows
  whose cells hold several words with even room between them passed for lines of text. Rows that start their cells at the
  same places after cells that end at different ones are a table now, whatever the room.
- **Paragraphs of one line each are kept apart.** Where every paragraph of a page is a single line, the space between
  them passed for its line spacing and they were joined into one. A line set off by more than 1.8 times the type size, on
  which the next word would still have fitted, ends its paragraph; the full lines of double-spaced text do not.
- **A running head is not a heading.** A short line set apart from the text under it is one, and so was the title a report
  prints at the top of every page. On its third page at the top or foot it is text; `omit_running_heads` leaves it out.
- **A first line indented by more than 40 points stays with its paragraph**, where it runs on to the edge.
- **A paragraph set against a table without rules is not its rows.** It starts where the first column does, and its
  lines became rows of one cell; a line that runs on past the table's last column ends the table.
- **Characters missing from files printed on macOS, and from ligatures.** A `ToUnicode` map may write one glyph's several
  characters with a space between them (`<0066 0069>`), as macOS does for ligatures and for Thai letters with their
  marks; white space inside a hex string is no part of it (ISO 32000-1 §7.3.4.3). `ภาษาไทยเป็นภาษา` read
  `ภาษาไทยเ(นภาษา`. A range that starts at several characters or at a surrogate pair (`<00660069>`, `<D835DC5B>`) was
  dropped whole; its last code unit now counts up (§9.10.3), so `Scientic` is `Scientific` again.
- **Fewer Korean words are cut by a space where their line broke.** A browser draws no space at a line's end, whether a
  word ends there or not, so `기준금리` over `를` read `기준금리 를`. A particle or a sentence ending that starts the next line
  now joins the word above, and so do the halves of a word that the page writes whole elsewhere, in paragraphs and in
  the cells of ruled tables. A break that neither shows keeps its space.
- **A line at the right edge of a page of one column reads where it stands.** A date over a letter, a signature under
  one, a unit under a table that stops short of the margin, or a letterhead with a part at either edge left a wide channel
  down the page and passed for a second column, read after everything else. Two columns stand side by side over more
  than one line; what does not is read from the top down. A table goes before the line under it at the edge it does
  not reach.

## 0.59.3 — 2026-12-24

### Fixed

- **Lines that open with the same words are not taken for columns.** Where the word spaces of three lines or more fell at
  one place, as in a list of items alike, the space was read as the gutter between two columns when it was about 0.4 em
  wide or the line's words were spaced evenly: each line was cut there, and its first words were read before the rest of
  every line.
- **A ruled table row that stands alone is read whole.** What a page break left of a table, when it was one row, was no
  table and no line either, and its cells were read among the text under it. It is a line of text now, its cells in
  order, two spaces between them; so is a title band drawn as one row of cells.
- **A number in a table at the foot of the page is not a page number.** In a ruled row with text in another column it is
  the table's, and is kept.
- **Two columns with a ruled table each are read one after the other.** The tables were taken out before the page was
  divided, and the blank left where they stood at one height cut the page across both columns. A table that breaks at the
  foot of one column now goes on before the text of the next.

## 0.59.2 — 2026-12-23

### Fixed

- **An article title that is the last line of its page is a heading.** The number and parenthesized title of a Korean
  article (`제7조(반출)`), set in the body's own size, was a heading only with its text under it. At the foot of a page
  or a column the text is on the next one, and the title came out as body text. What stands above it decides there: it
  is a heading after a chapter title, after a closed sentence, and after a line with room left at its end.

## 0.59.1 — 2026-12-23

### Changed

- **Content left out for how forms are nested is counted.** A Form XObject more than 32 forms deep was left out of the
  text without a word; it now counts in `undecodable_content_streams`, as the rasterizer has it, and strict parsing
  fails the page.

### Fixed

- **A small file whose forms paint one another many times over no longer takes practically forever.** Forms ten deep that
  each paint the next ten times are 10¹⁰ paintings from a file of 2 KB. Each form of a page is still painted the
  first time whatever its length, and painted again up to a million operators in all -- several times what the
  densest plot measured takes. Past that the form is left out and counted in `undecodable_content_streams`, and the
  rest of the page and the document is read; strict parsing fails the page (#47).
- **Bullets written as a code WinAnsiEncoding leaves unused are bullets.** 0x7F, 0x81, 0x8D, 0x8F, 0x90 and 0x9D stand
  for the bullet (ISO 32000-1 Annex D.2). 0x7F, which ReportLab writes, was dropped, and the items of a list ran
  together (#48).
- **A section title right under its chapter title is a heading of its own.** Two headings at most two points apart were
  joined into one (`Chapter 1 Purpose`), and the sections after it went under that; one closer to the body's size
  became text, or the start of the paragraph after it. Lines are now joined into one title only when they are set in
  one size. The same holds on the last lines of a page.
- **A Korean article title alone on its line is a heading where its type does not say so** -- `제3조(점검)` in the
  body's size, in a face with no bold.

## 0.59.0 — 2026-12-22

### Changed

- **A heading's level is its place among the headings of the whole document**, not of its page. The largest
  line of a page was a level-1 heading whatever the document's title was, so a chapter that opened its own page
  stood beside the title of page one instead of below it, and the outline of the Markdown was flat or upside
  down. The pages now report the size each heading was found by, and the levels are given when all of them
  are read. A numbered heading (`3.1`) stands as many levels below its chapter as its number is deep.
  `for_each_page`, which never holds the whole document, ranks a heading among the pages delivered so far; the
  two differ on the pages before a document's largest title.
- **`undecodable_content_streams` counts damaged streams too.** Compressed content that stops before its end or
  fails its checksum was read as far as it went and reported as if nothing had happened. What can be read is
  still kept, and the stream is counted, in a page, in a form and in a tiling pattern. Strict parsing fails the
  page, as it does for a stream that does not decode at all. Data that lacks only its checksum or its zlib
  header, or is followed by other bytes, is whole.

### Fixed

- **A title on the last line of a page is a heading** when its size says so; it had no text under it to judge by.
- **A section title set a little larger than the body, in a face with no bold, is a heading**: a few words
  that are no sentence, alone in their size over body text that starts at the same place. Entries of a contents
  page are not.
- **Damaged compressed data gives all of what was decoded before the damage.** Up to 32 KB of it was dropped.

## 0.58.0 — 2026-12-20

### Added

- **A list item carries the marker the page prints: `list_info.marker_text`** -- `3)`, `①`, `•`, `가.` --
  beside the number and the style it was read as. Plain text and table cells write it; Markdown lists stay
  `3.` and `-`.
- **`cargo binstall unpdf-cli` installs the release binary** instead of building from source: the package says where
  each platform's archive is.

### Fixed

- **Words that line up from line to line are not a table.** A program that draws text word by word, as Chrome
  prints a web page, starts the words of two Korean lines at exactly the same places when they have as many
  syllables, since every syllable is equally wide. Lines of headings and paragraphs became the rows of a table.
  A column now needs more than a word space before it on some row.
- **A sentence that ends short of the column ends its paragraph**, where the page gives no other sign: room
  left for the next word means the author ended the line. Entries of a reference list, and paragraphs set with
  no extra spacing, are no longer run together. A line full to its column's edge, one ending in an initial
  (`P. Malini, E.`) and one the next line continues in a small letter do not count.
- **A clause number opens its own paragraph after a closed sentence**: `(4)`, `가.`, `나)`, `제3조`.
- **`※` opening a line is text.** It was taken for a bullet and dropped.
- **`○○○` and `--` opening a line are text**, not a bullet followed by text.
- **A bullet character inside a line stays as it is.** The cleanup pass turned every `●`, `■` or `□` of a text into
  `•`; it now does so only where one opens the line.
- **A title of two syllables (`보고`, `목적`) can be a heading** when its size says so.
- **A line below a ruled table is no longer joined to the paragraph above it.** Once a table's
  text is taken out, the lines above and below it are next to each other in what is left, and when
  they were the only lines on the page the gap between them was the page's typical line spacing,
  so they became one paragraph -- placed before the table (`The figures are as follows. End.`, then
  the table). Lines are now never joined across a table, ruled or not; the line after it stays
  after it.
- **A ruled table in one column no longer splits a title in the other.** Lines of one size are read
  as one heading unless a table stands between them, and a table was taken to stand between any two
  lines above and below its top edge, wherever it was on the page. It now has to lie across both.
- **The line below a table without rules is no longer its last row.** A one-line paragraph a row's
  height below the table, at the page's text margin, was read as a row with one cell when the margin
  was within the column tolerance of the first column. A line that begins left of the edge the other
  rows share, at the margin of the text outside the table, is now text after the table.

### Changed

- **`unparser-shared` 0.13.** The errors that name the path they failed on come from its `fs_path`
  module instead of a copy here; the messages are the same. `pulldown-cmark-to-cmark`, which the
  `refine` pass writes with, goes from 22 to 23.

## 0.57.1 — 2026-12-15

### Added

- **`unpdf <file> -o <dir>` works.** Without a subcommand the output directory was taken only as
  the second argument, and `-o` -- which `convert` takes -- was refused as an unexpected argument. It
  is now accepted there too; giving both is an error.

### Changed

- The native library, command-line tool and bindings link `serde_json` 1.0.157, outside the range of
  RUSTSEC-2026-0649, -0650 (a stack overflow parsing a `Value` from untrusted input) and -0659;
  `serde` 1.0.230 and `pin-project-lite` 0.2.19 replace releases that were yanked.

### Fixed

- **Rendering a page with many small transparency groups no longer takes seconds.** Each group was
  given a layer as large as the page and composited over the whole page when it ended, so a page of
  600 groups of 10 pt took about 10 s at 150 dpi. A group's layer is now composited only over the
  bounding box of the clip in effect where it begins -- which includes the form's `/BBox`, as
  ISO 32000-1 §8.10.1 clips a form to it, and as MuPDF and PDFium size a group's buffer -- and the
  same page renders in about 0.15 s. Nothing outside that box changes, so the rendered pixels are the
  same. `render_page_with` charges a group's layer and its compositing the pixels of that box instead
  of the whole page.

## 0.57.0 — 2026-12-06

### Added

- **`TableFallback::Repeat`: a Markdown table in which a merged cell's text fills every position it
  covers.** With the default, a row under a vertical merge has an empty first cell, so a row read on
  its own -- a search hit, a chunk handed to a language model -- no longer says which group it belongs
  to. `Repeat` writes the merged text into each position the merge covers, across rows and columns, as
  `pandas.read_html` reads a spanning cell. Available as `"repeat"` in the FFI options JSON and the
  Python binding, `TableFallback.Repeat` in the .NET binding, and `--table-mode repeat` on the command
  line. Tables without merged cells render as before.

### Changed

- **`BlockRenderer::render_block_after` takes `&mut self`.** A list item is indented under the open item
  above it, so the renderer keeps the list items earlier blocks opened; render a page's blocks in order
  through one `BlockRenderer`, with `previous` `None` for the first block of a page. `render_block`
  renders one block on its own, outside any list. A caller holding the renderer immutably makes its
  binding `mut`.

### Fixed

- **A title just above a table could become the table's first row.** A table ruled under its header
  but not above it takes the line just above its top rule as its header when that line is short labels
  over two columns or more. A title set as two pieces whose word gap fell on a column boundary -- `3)
  외부` over the first column, `자원연계 사례 예시` over the second -- passed for two labels, so the title
  became a header row split in two and the table's real header moved down into its body. Labels of a
  header row stand a column apart; a line whose pieces each go on from the one before within a font
  size is one piece of text and stays out of the table.
- **Scanned pages stored as stencil masks were left out of the extracted images.** An image with
  `/ImageMask true` (ISO 32000-1 8.9.6.2) has no color space, so it could not be re-encoded and was
  dropped as an unsupported format -- most of the images of a scanned document, which are often
  fax-compressed masks. A mask is now extracted as a PNG of its marks in black on white, its
  `/Decode` array saying which samples are the marks.

- **With `extract_resources`, every page that shares a resource dictionary reported every image in it**
  (#45). A page's image blocks came from the images its `/Resources` names, not from what its content
  paints; a writer that keeps one dictionary for all pages (LibreOffice does) gave each page every image
  of the document, and the image was then attributed to page 1. A page now lists the images it paints
  with `Do` -- in its content, in the Form XObjects it paints and in the cells of the tiling patterns it
  fills with, as MuPDF and poppler count them -- so an image is on, and the resource of, the page that
  shows it. An image painted only by a tiling pattern's cell, which was not listed at all, now is,
  named after the pattern as an image in a form is named after the form (`P1_Im0`).
- **The standard cleanup joined a nested list item to the line above it.** It kept a line as a list
  item only when its marker was at the start of the line, so `   - North basin` under `1. Water levels`
  became `1. Water levels - North basin`; and it shortened every run of three or more spaces to two,
  the indentation of a list item included. A list item's line and its indentation are now kept.
- **Nested lists in Markdown were indented two spaces per level, which nests only under a bullet.**
  Under `1. ` an item's content starts at the fourth column, so a sub-item indented two spaces ended
  the numbered list and started a new one (CommonMark 0.31, 5.2). A sub-item is now indented to its
  parent item's content column -- three spaces under `1. `, four under `10. `, two under `- ` -- and an
  item with no open item above it is written at the margin instead of indented into the paragraph
  before it.

- **A number and its counter broken across the lines of a table cell are written as one word.** The
  lines of a cell in a ruled table were always joined with a space, so a break between a number and
  its counter read `1 호기` or `12 월`. Where the table's producer writes a space at the breaks that
  fall between words and the line above had no room left for the next syllable -- room on both sides,
  so a label centred in its column is not full because its end comes near the rule -- a number and the
  Hangul after it now join. A break between two Hangul syllables keeps its space: a cell lists items
  one per line as often as it wraps one, and a full line ending between syllables looks the same
  either way. A number and the Hangul counter after it (`2024년`, `제80조`) join the same way in
  paragraphs.

## 0.56.0 — 2026-12-02

### Changed

- **`Metadata::created` and `Metadata::modified` are `Option<jiff::Timestamp>`** (#44, @LucaCiucci). The
  `chrono` crate they were built on is flagged unmaintained (RUSTSEC-2026-0543); `jiff` has no
  advisory against it. A timestamp is one instant, which is what a PDF date names. Rust callers can
  read calendar fields with `jiff::tz::Offset::UTC.to_datetime(timestamp)`. JSON is unchanged: the
  same UTC string (`2024-01-15T10:30:45Z`), read and written. `chrono` is no longer a dependency.
- `RenderEvent::DocumentStart` now carries `Box<Metadata>`, so the streaming event enum stays small
  (#44). Callers constructing this variant wrap the metadata with `Box::new`.
- The command-line updater moves to `self_update` 1.3.4, which verifies release signatures with
  `ed25519-dalek` 3 and `curve25519-dalek` 5.1. The previous 4.1 release is in the range an advisory
  published on 2026-11-29 covers (RUSTSEC-2026-0620, an AVX-512 backend that a default build does not
  enable); the update path no longer links it.

### Fixed

- **A PDF date's UTC offset is applied.** `D:20240115103045+09'00'` was read as `10:30:45` UTC; the
  local time and the offset after it name the instant `01:30:45` UTC (ISO 32000-1 §7.9.4). `Z`,
  `+HH'mm'`, `-HH'mm'` and the spellings writers use for it (`+HH`, `+HHmm`, a missing closing
  apostrophe) are read; an offset no time zone can have is ignored and the date read as UTC.

### Removed

- **The `async` feature.** It turned on a Tokio dependency and nothing else: the crate has no
  asynchronous API. A manifest that names the feature has to drop it.

## 0.55.1 — 2026-11-28

### Fixed

- **Every package carries the notices of the crates it links.** The native libraries,
  command-line archives, Python wheel, NuGet package and npm package are built from Rust
  crates whose licences require their notices to travel with each copy; none carried them.
  `THIRD-PARTY-NOTICES` now lists every crate linked for the published targets with its
  licence text, after the notices of the data
  the library embeds, which it already carried.

- **The title of a contents page is a heading.** `Table of Contents`, set in the body's size in a heavy
  face with the page's entries in the same face below it, was written as a bold paragraph: the rules that
  keep a run of bold lines from becoming headings read the title as one of its own entries. A line that
  says only `Table of Contents` or `Contents` (a closing colon allowed), in bold at least body-sized, is
  now a heading. Of the 200 documents of the OpenDataLoader benchmark one reads better (heading score
  +0.23), none worse; of the 1,403 olmOCR pages none changes.
- **A chapter label opens the title below it.** `CHAPTER 1.` set above `CALIFORNIA` in the body's size
  was written as a plain line over a heading; book classes lay a chapter opening out this way, and the
  bare-number rule that already joins a `4` over `Basis Fields` did not cover it because the label is set
  smaller than the title and further from it. A line made of one of the words `Chapter`, `Part` or
  `Appendix` (capitalised) and its number, nothing else, now joins the heading directly below it when it is
  at least body-sized and within four of its own sizes above it. Of the 200 documents of the
  OpenDataLoader benchmark two read better (heading score +0.17, +0.13) and one reads worse (-0.06: its
  reference leaves the same kind of label as text); of the 1,403 olmOCR pages none changes.

## 0.55.0 — 2026-11-15

### Fixed

- **The Linux (glibc) library and command-line binary no longer require glibc 2.43.** 0.54.0 was
  built on a runner image whose libm versions `acosf`, `atan2f` and `log10f` at GLIBC_2.43, so its Linux
  library did not load on Ubuntu 24.04 or on the default .NET container images (glibc 2.39); the
  releases before it asked for 2.35. The glibc builds now run on an image with glibc 2.35, and the release
  stops when a binary asks for more than that. The requirement -- glibc 2.35 or newer; the musl archive
  has none -- is stated in the README.
- **An appendix letter numbers a section title.** A line in the body face's bold that opens with a
  section number is a title, but only digits and Roman numerals counted as one; an appendix numbered
  `B`, `B.1`, `C.2.1` was written as a bold paragraph. A capital letter, alone or followed by
  numbers, is now read as the number (a title that is a question stays text). Of the 200 documents of
  the OpenDataLoader benchmark one reads better (heading score +0.22), none worse; of the 1,403 olmOCR
  pages five change, all in their headings, and no test of that benchmark changes.

- **A bold section title set directly under a larger bold chapter title is a heading.** A short bold
  line in the body face stands for a title when it sits between plain lines and is followed by body
  text, but not when the line above is bold too -- a list of bold names, a bold paragraph. A chapter
  title (17 pt) over its first section title (12 pt bold over 10.9 pt text) was such a pair, so the
  section title was written as a bold paragraph. The line above no longer counts as a bold neighbour
  when it is itself a heading set at least two points larger. Of the 200 documents of the
  OpenDataLoader benchmark two read better (heading score +0.46 and +0.12), none worse, the overall
  score 0.9016 to 0.9031; of the 1,403 olmOCR pages 17 change, all in their headings, and no test
  of that benchmark changes.

- **A CID font's registry and ordering, and an ICC profile's component count, may be indirect objects.**
  The `Registry` and `Ordering` strings of a `CIDSystemInfo` and the `/N` of an `ICCBased` profile were
  read only when written in place, so a file that stores them as references (valid under ISO 32000-1
  7.3.10, and followed by PDFium's and pdf.js's dictionary readers) lost the font's character collection
  -- and with it the predefined CMap lookup -- or fell back to the profile's name instead of its device
  color space. Both are now followed through the reference; every other number, name and string entry of
  the same readers already was.
- **A TrueType font under `Identity-H` with a `/CIDToGIDMap` stream is read through the map.** The text
  of such a font with no `/ToUnicode` was recovered from the font's own `cmap`, which is keyed by glyph
  index, but the codes in the page are CIDs; the codes were looked up as if they were glyph indices, so
  every glyph the map moved was lost or read as another character. The table is now re-keyed by CID
  through the stream (ISO 32000-1 9.7.4.2); with `/Identity`, or no entry, the CID is the glyph index
  as before.
- **A file that cannot be read says which file.** The error for an input that does not exist or cannot be opened
  named only the operating-system text ("No such file or directory"), so a caller handing in several paths could
  not tell which one failed. It now reads `I/O error: cannot read '<path>': <os text>`; the `io::ErrorKind` is kept,
  the original error stays reachable as its source, and the classification is still `ErrorKind::Io`.

- **The CLI names the file or folder it could not create or write.** An output folder that cannot be created, or a
  file that cannot be written, was reported with the operating-system text alone; it now says `cannot create output
  directory '<path>'` / `cannot write output file '<path>'`, so a command with both an input file and an output
  folder shows which one is at fault. Exit codes and successful output are unchanged.

- **Text set in the Symbol font by a word processor is read.** Word writes bullets, minus
  signs, Greek letters and math symbols in the Adobe Symbol font as a composite font with no
  ToUnicode map, whose embedded TrueType program has only the Windows symbol cmap
  (platform 3, encoding 0). That subtable was never selected, so every such character was
  dropped: a `lm W⁻¹` or `cd m⁻²` came out with its exponent's minus sign missing, bulleted
  items lost their bullets, `σ ∂ ∑ Δ` vanished from formulas. For a font named Symbol, the
  subtable's codes (`0xF000` + a code of the font's own encoding, ISO 32000-1 §9.6.6.4) now read
  through the Adobe Symbol encoding. Another symbolic font's codes mean something else and are
  still left unread. Of the 4,700 documents of the public benchmarks and corpora we measure,
  149 carried such a font; the page statistics now report 19, and of the Symbol-font characters
  MuPDF reads in them unpdf reads 76 %.
- **The relation and operator symbols of the AMS symbol fonts are read.** A page set in
  `MSAM`/`MSBM` without a ToUnicode map read `⩽` as `6`, `⩾` as `>` and `ℏ` as `~`, because the
  fonts' own glyph names (`lessorequalslant`, `greaterorequalslant`, `lessorsimilar`,
  `greaterorsimilar`, `defines`, `planckover2pi1`, `subsetnoteql`, …) are in no glyph list. Twenty-one
  of them now read as their characters (`⩽ ⩾ ≲ ≳ ≜ ℏ ⊈ ◀ ▶ ⊺ ⊛ ⊠ ∡ ∤ ⋊ ⋉ ↛ ≰ …`). The end-of-proof
  box is left out, as the output turns a box into a list bullet. On the math benchmark pages that
  carry them (25 of about 1,400), the symbols are the only change.
- **The pieces of a tall delimiter are Unicode characters, not private-use code points.** A
  parenthesis, bracket or brace drawn by stacking pieces (`parenlefttp`, `braceex`, …) gave the
  Adobe Glyph List's corporate-use values (`U+F8EB`–`U+F8FE`), which mean nothing to a reader of
  the text; they now give the characters Unicode made for them (`⎛ ⎜ ⎝ ⎧ ⎨ ⎩ ⎪ ⎡ ⎢ …`,
  U+239B–U+23AE). On the math benchmark pages that carry them (46 of about 1,400), the
  replacement is the only change.
- **The big delimiters, operators and accents of TeX's math extension font are read.** The
  font's own glyph names (`parenleftbig` … `parenleftBigg` for four sizes of a parenthesis,
  `summationtext` / `summationdisplay`, `integraldisplay`, `radicalbig`, `hatwide`, …) are in no
  glyph list, so a formula's sum, product and integral signs came out as the letters of their
  character codes (`X`, `Q`, `Z`) and its big brackets and radicals as other characters. Each
  name now reads as the character it draws (`∑ ∏ ∫ √ ( ) [ ] { } ⟨ ⟩ ⌊ ⌋ ⌈ ⌉`, the n-ary
  union, intersection, `⨁ ⨂ ⨀` and the wide accents `ˆ ˜`); the pieces that stack up a tall
  delimiter keep the glyph list's reading. A line holding only such an operator (the sum sign
  above its limits) is no longer dropped as a layout fragment. On a benchmark of about 1,400
  pages, 327 read differently — 319 of them mathematics papers — all through these names and
  this rule, with no score changing.
- **A glyph named by a bare decimal number is read as the character of that value.** Tools
  that convert bitmap fonts into Type 3 fonts name each glyph after its character code
  (`/72` for `H`), and no standard glyph list has such a name, so a font without a ToUnicode
  map came out as its codes (control characters and punctuation) instead of its text. Control
  characters and values beyond Unicode stay unnamed. MuPDF reads these names the same way
  (`fz_unicode_from_glyph_name`: a name of only decimal digits is the code point). A
  reference-list page set in such a font went from 987 characters of punctuation to its full
  text (99 % character agreement with MuPDF); in the roughly 4,700 documents of the public
  benchmarks and corpora we measure, no other output changes except one page whose font
  encodes private glyph codes, unreadable before and after.
- **Hangul fonts that name the `KSCpc-EUC-H` CMap are read.** The PC variant of the EUC-KR
  CMap (ISO 32000-1, Table 118) is what Korean authoring tools of the 1990s wrote for their
  Hangul fonts, usually without a ToUnicode map. Only `KSC-EUC` and `KSCms-UHC` had a table, so
  a font naming `KSCpc-EUC-H` gave no text at all: a five-page journal article lost the
  body of three of its pages (about 60 % of its characters) without a trace in the output.
  Its character codes now resolve through the Adobe-Korea1 collection like the other Korean
  CMaps, and the article reads the same text as MuPDF on every page. The other legacy
  CMaps of Table 118 that still have no table (seventeen, about 176,000 code points in all) are
  now listed in a test with their status, so a gap is a choice that is written down; none of
  the roughly 4,700 documents of the public benchmarks and corpora we measure uses one.

- **Text drawn again on top of itself is read once.** A producer can make a word bold, or give
  it a shadow, by showing the same string a second time in the same place (exactly, or a
  fraction of a point off). The page shows one word; the content stream holds two runs, and
  both were read — `CollectionCollection`, `Page Page 22`, a heading repeated five times, a
  table cell whose text could not be found. A run that repeats an earlier run — same text,
  same font and size and direction, within a tenth of an em — is now dropped, and the run the
  stream draws first stays (Apache PDFBox does the same by default,
  `suppressDuplicateOverlappingText`; pdfplumber offers it as `dedupe_chars`). Equal words
  anywhere else on the page — a column of `0`, the same label on two lines — are different
  marks and stay. On the 1,403 olmOCR-Bench pages 4 more table tests pass and none fewer, 20
  outputs change (every one a doubled word or heading read once; a page number that was
  doubled into `0606` is now a page number and is left out), and none of the 200
  opendataloader-bench documents changes in any score.

- **Rules that frame text are not a table.** A box drawn round a page of typewritten text — a
  report printed with `|` and `=`, a form's instructions — gives a ruled grid whose cells are
  empty but one or two. It was kept as a table that holds hardly any text and written as one
  paragraph per row, so the cell's sixty-odd lines became a single run (4,698 characters, no
  line break). A ruled grid with that little text in it (the test a stream-detected table
  already passed: two rows and two columns at least, fewer than a quarter of the cells filled,
  a top row that names no column) is now left to the page's text, which keeps the lines as
  printed (a fixed-pitch listing is a code block). On the 1,403 olmOCR-Bench pages no test
  changes, 15 outputs change — that page (65 lines instead of 1), and chart and diagram pages
  whose axis numbers and labels were a double-spaced row of a frame (now their own lines) —
  and none of the 200 opendataloader-bench documents does.

- **A table's caption between its rules is not a row of it.** In a table ruled across but not
  down, a caption drawn inside the first band (`Table 4. Top wheat cultivars planted in Kansas by
  district and percent of seeded acreage.`) is one run across the whole width: it crosses every
  gap between the columns, and being a sentence rather than a label it was not excused, so the
  table lost the columns that its header cells span (three groups of a name and a share came
  out as two columns, then four). A first row that is one run beginning `Table` or `Figure`
  and a number, with at least three words after it, is now left out of the table and stays text
  above it. On the 1,403 olmOCR-Bench pages 9 more table tests pass and none fewer, and 3
  outputs change — that table (now six columns) and two more whose caption left the first
  row; none of the 200 opendataloader-bench documents changes.

- **Cells spread across a row by character spacing are cells.** A producer can set a table row's
  cells apart with `Tc` instead of moving the text position: `4.089 Tc (\)D) Tj` puts four ems
  after every glyph, so two glyphs stand 41 pt apart. Read as the letters of one word, they
  became one run that crossed every gap between the columns (`(NORTHWEST)DISTRICT 40`), and a
  ruled table lost its columns. Character spacing of three ems or more after a glyph is now room
  between cells, as a `TJ` adjustment of that size already was: each glyph of a measured
  single-byte font is its own run, placed where the spacing leaves it, and its extent stops
  where the glyph does. Tracking up to two ems is still the letters of one word. On the 1,403
  olmOCR-Bench pages 5 more table tests pass and none fewer (a three-district table of cultivars
  goes from 2 columns to 4, its header cells no longer run into each other) and 23 outputs change:
  a timetable's stop numbers at both margins (`44` → `4 … 4`), digits of a table's figures set in
  their own columns (`84` → `8 | 4`), words that `Tc` had glued around a formula's symbols, and a
  chart axis whose labels were joined (`01234567` → `0 1 2 3 4 5 6 7`); one table of marks
  across regions loses three of its seven columns where its figures were spread by `Tc`.
  None of the 200 opendataloader-bench documents moves in score (3 outputs change, in formulas).

- **Lines of text above a table are no longer taken into it.** A region that passed as a table
  could begin with the last lines of the paragraph before it, its caption, or a running head: their
  words fall where the table's columns do, so each word became a cell (`to | administration | of an
  | anticonvulsant but | other` above a table's caption and header). The rows at the head of a
  region that are lines of running text (even word spaces, words rather than figures) are now set
  aside and go back to the page's text, and the table's columns are read again from what is left.
  A row of labels over the columns, which spaces like a line of text, stays: a row holding two cells
  at least, at least 0.6 of whose spans begin at the columns of the rows under it, is the header.
  The foot of a region is not trimmed: measured, the same rule there moved a dozen more outputs
  for a lost test. On the 1,403 olmOCR-Bench pages 2 more tests pass and none fewer, and 15 outputs
  change (page headers, titles and paragraph tails leaving tables; formula-fragment tables of
  mathematics pages and a dictionary's two columns shift by a row); one of the 200
  opendataloader-bench documents changes, with no score moving.

- **A small table with a two-line header keeps its columns.** The whitespace reader drops a column
  boundary that more than a tenth of a region's rows run across, except for a header at the top
  (fewer than half the rows, up to four). A table of two header lines over two rows of cells is
  exactly half, so the labels centred over their columns (`The earned income`, `The phaseout`)
  counted as text running through the boundaries and every column was lost: a statute's
  three-column amount table came out as a line of text. Exactly half is now a header when what
  crosses the boundaries is a label (four words at most, with a letter or a digit in it), not a
  sentence or a leader of dots. When a region is skipped for having fewer than two columns left
  the debug log now says so (it was silent). On the 1,403 olmOCR-Bench pages 2 more table tests
  pass and none fewer, and 2 outputs change (that table, and a clinical table of fits whose
  caption row and two lines of the text above it now join it); none of the 200
  opendataloader-bench documents changes.

- **A table whose groups of rows have a name each is one table.** Figures set in pairs of rows
  under group names («Revenue:», «Adjusted EPS:», «Reported EPS»; «Domestic Applicants»,
  «International Applicants»; a course list under «Foundation Courses») came out as lines of
  text: each pair is two rows, too few to read as a grid, and the single-line name between two
  pairs ended the run of rows. A line that is only a short name (four words at most, one of
  them of four letters or more, set at or left of the first column) between two rows whose
  runs fall in the same columns, left or right edges alike, now continues the run; the name is
  a row of the table, it does not count as text crossing a column channel, and, when no more
  than two rows in five are names, its empty cells do not count against the grid. Fragments of
  a formula, lines of running text and leaders of dots are not names. On the 1,403
  olmOCR-Bench pages 11 more table tests pass and none fewer, and none of the 200
  opendataloader-bench documents changes; of the 9 outputs that differ, 3 are tables that were
  not tables (a dictionary page, a page of formula fragments, a sidebar), 1 is a form read as
  a label/value table, and 1 is a scanned page of mathematics whose garbled lines now form a
  table.

- **A column of running text beside a sidebar of short entries is no longer read as a two-column
  table.** A page with a text column and a narrow sidebar, set close together, was read as one
  table whose rows paired a line of the text with an unrelated line of the sidebar, so the sentences
  of the text were cut across rows and broken by the sidebar's entries. The check that tells text
  columns from table cells counted only lines on adjacent rows that run on into the next, and the
  sidebar's complete entries, and the text's own gaps between paragraphs, hid the text. A column is
  now also judged on its own: eight lines or more, six words or more on average, most of them
  wrapped at one measure (their right edges within a sixth of the column's width of the widest) and
  most of them left open without a closing stop, is a flow of text, and the region is not a table.
  Cells that wrap (one grid of whole rows) are exempt, and nothing reads the case of the next line,
  which says nothing in a language that capitalises its nouns. On the 1,403 olmOCR-Bench pages this
  alters 3 outputs (2 more tests passed, none fewer; the other two read as text, with an address
  block under its own heading and a bibliography no longer carrying the page footer as its last row)
  and none of the 200 opendataloader-bench documents.

- **`image_coverage` is exact on a page of any number of image paints.** Past 256 paints (a scan
  tiled in strips, say) the union was measured on a grid of 400 by 400 points instead of exactly,
  so strips lying between the points counted for nothing: 300 strips half a point wide, each
  between two points of the grid, gave `image_coverage` 0 for a page they cover by more than a
  third. The union is now measured exactly however many paints there are, by a sweep across the
  page over the paints' left and right edges with the covered height kept in a segment tree, in
  O(n log n) time, and its share of the page is taken in `f64`, so a page too small for an `f32`
  area keeps its coverage. `bilevel_image_coverage` is measured the same way. Below 257 paints it
  agrees with the exact method it replaces, up to rounding; no text output changes. (#42, @erkurtharun)

## 0.54.0 — 2026-11-04

### Added

- **`omit_running_heads`: leave a page's running heads and feet out.** An option of `ParseOptions`
  (`with_omit_running_heads`), of the C ABI's options JSON, of the C# `ParseOptions`, of the Python
  `options` dict and of the CLI (`--omit-running-heads`), off by default. A page shows no
  repetition to a reader of one page, so the judgement is its own layout: a line in the top or
  bottom eighth of the page, no larger than the body and standing clear of it by more than a blank
  line (or set smaller than it), at most three fifths of the body's width. A title, a table's first
  row at the top, a line as long as a body line and a footnote at the foot (it opens with a number
  or a mark) are kept. What is omitted is counted in `omitted_page_number_chars`. It is for a
  pipeline that handles one page at a time: on the 1,403 olmOCR-Bench pages it passes 205 more
  tests and 24 fewer, while on documents whose reference keeps the running heads it costs
  accuracy (ODL overall 0.9016 to about 0.89), which is why it is an option and not the default.
  With the option off every output is byte for byte the same.
  The wasm package has it as `ParseOptions.withOmitRunningHeads(enabled)`.

### Fixed

- **Two columns of text under a table, in the same frame, no longer give the table their columns.**
  A table ruled off at the top and the foot of a page, with the page's text in two columns under it
  between the same rules, was read as one run of bands, and its columns were taken from the last
  band: the text's single gutter. A table of six columns came out as two, with its rows run
  together and the text below it inside the last of them. A band that is itself a page's text in
  columns now ends the table above it. On the olmOCR-Bench pages this alters 1 output, scores
  +2 / −0 tests, and leaves all 200 ODL outputs unchanged.
- **A page of text in two columns with a figure's caption across both is not read as a table.**
  Between a running head's rule and a foot's, two columns of sentences are the page's text, but
  the lines of a caption set across the gutter stretched the left column over the right, the two
  overlapped, and the page came out as a table whose rows interleave the columns. A few lines
  across the gutter, each of six words or more, are now left out of the columns' widths when the
  columns do not fit without that; a heading of a few words, a tick label that overhangs the
  gutter and many lines across are not, and a page the old check took for text is still text.
  On the olmOCR-Bench pages this alters 1 output, scores +2 / −0 tests (both in the multi-column
  set), and leaves all 200 ODL outputs unchanged.
- **Text set at an absurd size or position no longer allocates gigabytes.** The column and
  table-cell gap searches profiled the width their text spans in bins of two points (half a
  point for table cells), so a run at a 90-million-point font size, or text placed at 1e30,
  asked for a profile of billions of bins: 2.7 GB for a 1 KB page, or a capacity overflow. A
  profile now holds at most 65,536 bins and widens them only for text spread over more than
  131,072 points (32,768 for table cells), which no real page reaches. Text spread past the
  largest float, and a cut that would leave one side of a region empty, leave the region
  unsplit instead of recursing until the stack overflows.

## 0.53.1 — 2026-11-04

### Fixed

- **A page's body set in two columns between its running head's rule and its foot's is not read
  as a table.** The two rules bound the page, the gutter is the one gap no line crosses, and a
  page of lines too short to read as long cells (five or six words) came out as a two-column
  table whose rows interleave the columns: a sentence is not one run of text in the output. Two
  columns that each run across two fifths of the table or more, standing side by side, in lines
  of sentences (at least two and a half words a run, twelve lines or more), with nothing else but
  narrow strips, are the page's text. A table of two wide columns of one-word entries, or one
  whose columns overlap because a heading runs across them, is still a table. On the olmOCR-Bench
  pages this alters 6 outputs, scores +8 / −0 tests (all in the multi-column set), and leaves all
  200 ODL outputs unchanged.
- **A page turned by `/Rotate` is read as it is shown.** A landscape table written into a
  portrait content stream and turned by `/Rotate 90` was read on its side: every column was a
  line of text and every row a column (`| Value | 10 20 |` over `| Name | alpha beta |`), and a
  page's running heads and folios were looked for at its left and right edges. The turn is now
  the first matrix of the content stream (ISO 32000-1 §7.7.3.3), for the text, the rules, the
  link areas and the margins alike, as the rasterizer already paints such a page. A page without
  `/Rotate` has the identity turn and reads as before: on the olmOCR-Bench and ODL pages
  without it every output is byte for byte the same. Of the 15 olmOCR-Bench pages with `/Rotate`
  11 outputs change, scoring +8 / −0 tests (7 of the 188 table pages are turned; they passed
  0 of 30 table tests, they now pass 8), and no ODL output changes.
- **A table ruled between its records, each a short key with a description that wraps, is read
  as a table.** In a glossary or a list of options a band between two rules holds one line with
  text on both sides of the gap and the description's further lines to its right, so a band
  alone shows no column, and the wrapped lines counted as long cells, which read as prose. Two or
  more such bands whose descriptions start at one x are now a table with a row per band, the
  description staying in its cell. One band is a note with a label and is left alone, as is a row
  of three cells, which is three columns, and a key or description without words (a chart's
  figures between its rules). Records inside a frame drawn round them are read the same way:
  the rules of a frame find one column, and a column whose cells hold paragraphs is declined as
  text drawn in boxes. On the olmOCR-Bench pages this alters 4 outputs on top of the change
  below, scores +11 / −0 tests, and leaves all 200 ODL outputs unchanged.
- **A table with a double rule above and under it is read as a table.** A journal draws the
  rules above and under a table twice, two or three points apart. The strip between the two
  strokes holds no text but counted as a band, and a table with four bands of which two were
  empty was taken for a chart's gridlines and set as running text. Rules of one extent closer
  than three points are now one rule, as pdfplumber's `snap_tolerance` has it. A line of text
  still fits between rules that are further apart.
- **A column of text beside a ruled table no longer pulls the table's rows together.** The lines
  of a ruled table were formed from every line of text on the page, so body text in the next
  column, a couple of points off the table's baselines and in larger type, joined a row's line
  and decided which row it was in: the last two rows of one table became one row (`YOBr YOI`)
  with an empty row under it. Only text that starts inside the table's columns forms its lines.
  On the 1 403 olmOCR-Bench pages the two changes alter 23 outputs, score +5 / −0 tests, and
  leave all 200 ODL outputs unchanged.
- **A form field whose type, name or flags are indirect objects is read.** An entry may hold its
  value as an indirect object (ISO 32000-1 7.3.10), which PDFium and pdf.js follow. `/FT 5 0 R`
  made the field vanish from `form_fields`, `/T 5 0 R` left it with an empty name, and
  `/Ff 5 0 R` read a radio button as a check box. All three are read through the reference now
  (the value entry already was).
- **A link over text with a subscript or superscript is written as one link.** One link
  annotation over `CO` and a subscript `2` reached the output as `[CO](u)[2](u)`: two links to the
  same address, because a link label carries one style and the subscript changes it. Markdown
  writes a script's text as the line's own, so adjacent links to one address that Markdown
  writes the same way (same bold, italic, underline and strike-through) are now one link,
  `[CO2](u)`, as the same text outside a link is already one run.
- **A ruled table keeps its columns when a title or a group heading spans them.** Between two
  rules the columns are the gaps no line of text crosses, with a fifth of the lines allowed to
  cross; in a table of nine lines, a title and a heading that each ran across the first two
  columns closed the gap, and the table was read with one column fewer (`pH (1 % in water)
  4.0 - 8.0` in one cell). A line that is one run of text and short enough to be a label (at
  most ten words) no longer closes a gap that at least three lines set in cells keep open, as
  pdfplumber's text edges ask of at least three words; a paragraph under the table still does.
  A line that spans the table is placed in the column it starts in, as the lines below it are.
- **Python: a page number a C `int` cannot hold raises instead of reading another page.**
  `render_page` and `get_page_stats`, as functions and as `Document` methods, passed the number
  to ctypes, which wraps it, so page `4294967297` rendered or measured page 1. They now raise
  `UnpdfError` with `ErrorKind.PAGE_OUT_OF_RANGE`, as `Document.page_size` does, and a number
  of more digits than Python converts to a string raises it too instead of `ValueError`.

## 0.53.0 — 2026-11-03

### Added

- **Breaking: a page reports how much of it bilevel images cover.** `bilevel_image_coverage`
  (page JSON, `unpdf_page_stats`, .NET `PageStats.BilevelImageCoverage`, Python `get_page_stats`)
  is the part of `image_coverage` made up of image masks, images of one bit per component and
  CCITT or JBIG2 coded images, 0 to 1: the union of their paints, clipped to what the page shows.
  It is read from the image dictionaries, nothing decoded, so a black-and-white page scan can be
  told from a photograph or a figure that covers as much of the page. `Page` and
  `parser::PageFacts` gain the field: Rust code that builds or matches either exhaustively needs it.
- **Breaking: a page reports how many codes its discarded text runs held.** A page that lost one
  word and a page that lost all its text could report the same `suppressed_text_runs`.
  `suppressed_text_codes` (page JSON, `unpdf_page_stats`, .NET `PageStats.SuppressedTextCodes`,
  Python `get_page_stats`) counts the codes in those runs, so the text lost can be weighed
  against `painted_text_chars`; each `unreadable_fonts` entry carries its share in `codes`, so a
  reason such as `unmapped_codes`, whose glyphs the page may show, can be left out.
  `UnreadableFont` gains `codes` and `DecodedText` gains `suppressed_codes`: Rust code that
  builds either with a struct literal needs the field.
- **A page's size is read before it is painted.** `PdfParser::page_size(page, region)` returns
  the `PageSize`, in points, that `render_page` paints, crop box and `/Rotate` applied, and
  `PageSize::pixels(dpi)` the pixels a `dpi` paints, by the arithmetic `render_page` sizes its
  bitmap with, so a caller can size a bitmap or check a candidate `dpi` before painting. C ABI:
  `unpdf_page_size`, `unpdf_page_pixels`; Python: `Document.page_size`, `PageSize.pixels`;
  .NET: `UnpdfDocument.GetPageSize`, `PageSize.Pixels`.
- **Breaking: a page reports the colors it could not convert.** `RasterGaps::colors` (`colors` in
  the `unpdf_render_page` info, .NET `RenderGaps.Colors`, Python `RenderedPage.gaps`) counts the
  fills and strokes (each path a Type 3 glyph paints among them), runs of text in other fonts and
  stencil masks painted in a color the renderer does not convert: a `DeviceN` or `Separation`
  whose transform or alternate space it cannot evaluate, a color space the page does not define,
  or a color its space gives no value for. Such a color was painted as a tint of its first
  component, or as the color before it, and counted nowhere; it is now painted in the shade of
  its strongest component, dark where the tint is high, and counted. Rust code that builds or
  matches `RasterGaps` exhaustively needs the new field.
- **Breaking: `Lab` colors are converted.** A `Lab` space is read, with its `/WhitePoint` and
  `/Range`, as the color space of a fill, stroke, shading or image, as the alternate space of a
  `Separation` or `DeviceN` and as the base of an `Indexed` space, and converted to sRGB by
  adapting its white point to D65 with the Bradford transform. A `Lab` rectangle used to be
  painted black from L* 1 up, and a `Lab` image was dropped as unsupported by the renderer and
  by resource extraction alike. Rust code that matches `ImageColorSpace` exhaustively needs the
  new `Lab` variant.
- **A sampled tint transform of several inputs is read.** A `DeviceN` of two to eight colorants
  whose tint transform is a sampled function (type 0) converts through it, interpolating linearly
  across every input; it was read as a function of its first input, and the space fell back to a
  tint. One whose `/Order 3` asks for cubic interpolation is counted as a color that does not
  convert.
- **Sampled functions are charged to the render budget.** One that a color space, an image or a
  shading holds is charged its samples and its stream's bytes before it is read, whether the
  space then reads or not: once for each name a color space has in each content stream painted
  (the page's, a form's, a pattern cell's or a soft mask's), and each time an image is drawn, a
  shading painted or a shading pattern set. Its stream is decoded only as far as its table
  reaches, and one whose filters expand before the last is not read. Evaluating a shading's
  sampled function, and converting a color through a sampled transform, a `Separation`'s
  included, are charged the samples they read: for each color set, each color of a shading and
  each pixel of an image, or each value a sample can take in an image of one colorant and at
  most 8 bits. Such an image whose transform gives no color for one of those values is counted
  in `RasterGaps::images` rather than converted pixel by pixel. `PdfBackend` gains
  `named_color_space_with`, `named_pattern_space_with`, `image_xobject_with`,
  `inline_image_with`, `shading_with` and `shading_pattern_with`, which take the charge as
  `admit` and by default call the lookup without it.
- **Breaking: a rendered page paints its annotations.** Each annotation's normal appearance
  (`/AP /N`, the state `/AS` selects) is fitted to its `/Rect` as ISO 32000-2 §12.5.5 defines and
  painted over the page's content in annotation order, in a graphics state of its own, its isolated
  groups blending with nothing beneath them. Annotations flagged Hidden or NoView, Invisible ones of
  a type the standard does not define, pop-ups and annotations without an appearance are not
  painted, nor counted among the first 4096; NoZoom and NoRotate are not applied. An appearance that
  cannot be painted (no stream, one that does not decode or has no `/BBox`, states with no `/AS`, a
  malformed `/Rect`, an annotation `/BM` that is not a name or names a blend mode other than Normal,
  or past the first 4096 annotations of a page, which are not read) is left out, and one holding a
  knockout group or soft mask, an isolated group past four nested group layers, a group that is not
  isolated painted under an alpha, blend mode or soft mask, or a form nested more than 32 deep is
  painted without it; each is counted once in the new `RasterGaps::annotations` (C ABI
  `gaps.annotations`, .NET `RenderGaps.Annotations`, Python `RenderedPage.gaps`). `RasterGaps` gains
  a field, so Rust code that builds or matches it exhaustively needs it.
  `PdfBackend::annotation_appearances` places the appearances and `PdfBackend::form_xobject` reads
  each as it is painted; `PdfBackend::form_xobject_id` finds a form without reading it,
  `PdfBackend::group_attributes` gives its `/I` and `/K`, `PdfBackend::ext_gstate_ref` gives an
  `/ExtGState` with its soft mask's group unread (`SoftMaskRef`), and `PdfBackend::pattern_id`,
  `PdfBackend::shading_id` and `PdfBackend::font_id` find a pattern, a shading or a font without
  reading it. A form a `Do` paints is read once per page, from the page's content, an annotation, a
  tiling pattern's cell or a soft mask alike, and counted once if its stream does not decode; a soft
  mask's group, or a pattern or shading a resource refers to, is read once per page too, a font it
  refers to loaded once for the page's content and annotations, and an `/ExtGState` resource read
  once per page for each form that names it. Forms in a pattern's cell or a soft mask are expanded
  as they are painted, each `Do` of one a step of the budget, as is each form nested past 32. Text
  extraction is unchanged.

### Changed

- **Breaking: a JPEG without an Adobe marker is decoded as its `/ColorTransform` says** (ISO 32000-1
  Table 13). `/ColorTransform 0` keeps three components as they are stored instead of turning them
  back from YCbCr, and `1` turns four back from YCCK; the last Adobe marker before the first scan
  still decides where the JPEG has one, and a JPEG whose markers cannot be followed to that scan, or
  that has an Adobe marker after it, is counted in `RasterGaps::images`. One the decoder reads
  otherwise than its markers say, such as three components a marker calls YCbCr but whose ids spell
  R, G and B, is counted in `RasterGaps::images`; it was painted as the decoder read it.
  `CodecParms::Dct` carries the value: Rust code that matches `CodecParms` exhaustively needs the
  new arm.
- **A linked citation in styled text is written as one emphasis.** Text, a link and text in the
  same style were three emphases around one phrase, `*(*[*Name 2007*](url)*)*`; they are now
  `*([Name 2007](url))*`. Only where both neighbours are not word characters, so a delimiter never
  lands against a letter and the link's brackets stay whole; a group beside a word, or one that
  ends in a link, is written run by run as before. Only the Markdown changes; the JSON does not.

### Fixed

- **A JPEG-coded image is read through its declared color space.** One in a gray, `Indexed`,
  `Separation` or `DeviceN` space is decoded to its samples, `/Decode` applied, and converted
  through that space; a `DeviceN` or `Indexed` one was painted as the RGB or gray it decodes to.
  A JPEG is counted in `RasterGaps::images`, where it was painted as the RGB it decodes to, when
  its space is one the renderer does not read, when it has another number of components than
  its space takes, and when a four-component one in a `DeviceN` space was encoded as YCCK.
- **An image whose soft mask does not decode is counted in `RasterGaps::images`.** It was painted
  without its mask, as if opaque, and counted nowhere.
- **An inline image is read past a comment before its `ID`, and an indirect `/Subtype` is followed.**
  The dictionary of a `BI` image may be followed by a comment before `ID`, and an XObject's
  `/Subtype` may be an indirect object; `render_page` now paints such images.
- **A three-component JPEG whose Adobe marker says it is stored untransformed is painted.** It
  was read as CMYK, failed and left the image white.
- **A rendered page counts the text it drops, and keeps pattern-filled text legible.**
  `RasterGaps::text_runs` now counts a run that shows a code whose glyph has no outline when the
  code's text does not decode or is more than whitespace and default-ignorable characters (such
  as a zero-width space or a soft hyphen), a Type 3 glyph procedure nested past four deep, and
  text shown before any `Tf`, each only where it would show, as for a glyph that cannot be drawn.
  `PdfBackend::blank_code` judges such a code, and `render_page_with` charges the text it
  decodes to, control characters included, once per font and code.
  `undecodable_content_streams` counts a Form XObject nested past 32 deep, which is left
  unpainted. Text filled with a pattern that is not painted (a mesh or function shading, a tiling
  pattern nested too deep, or one whose cell was not painted in full) used to vanish; it is
  painted in black, in Type 3 fonts too, and the pattern is counted in `shadings`. A stencil mask
  filled with a pattern was painted in the color set before it; it now takes the pattern as a
  path does, and one that is not painted is counted, painted in black in a Type 3 glyph and not
  at all elsewhere.
- **A stroke color space set to one the renderer does not convert no longer starts white.** `CS`
  starts the stroke at full tint, as `cs` starts the fill, and a color that fails to evaluate no
  longer keeps the one before it.
- **A sampled function's outputs are clipped to its `/Range`** (ISO 32000-1 §7.10.2), in a
  shading as in a tint transform; a `/Decode` past the range gave colors outside it.

## 0.52.3 — 2026-11-03

### Fixed

- **Deeply nested arrays and dictionaries no longer overflow the stack.** The object and
  content-stream parsers recursed once per level, so an image dictionary holding 1,000 nested
  arrays, or a content-stream operand of 3,000, aborted the process -- a stack overflow no
  caller can catch. Arrays, dictionaries and indirect objects now nest at most 64 deep, PDFium's
  bound: a deeper object, an inline image dictionary included, fails to parse as a malformed one
  does, and a deeper content-stream array is cut at the bound. The rest of the page is read.
- **A code range whose target passes `u32::MAX` no longer overflows.** A `ToUnicode` `bfrange`
  such as `<00> <01> <FFFFFFFF>`, an embedded CMap's `cidrange` and an embedded TrueType `cmap`
  format-12 group overflowed while they were read -- a panic in a build with overflow checks,
  and otherwise a code read as another. A code whose target would pass the limit now maps
  nothing, as a code the font leaves out.
- **A malformed `ToUnicode` CMap or embedded TrueType `cmap` no longer panics.** A `ToUnicode`
  destination holding a byte that is not UTF-8, such as `<01> <000\xFF>`, was sliced inside a
  character, and a `/FontFile2` program whose `cmap` declares more bytes than it holds was read
  past its end: a panic in a release build too, which failed the whole document. The hex digits
  are now read as bytes, and the `cmap` against the bytes present with offsets that cannot
  overflow on 32-bit targets. A damaged entry maps nothing, as one the font leaves out, and the
  page keeps its other text.
- **A `/Differences` code outside a byte no longer overflows or lands on another code.** The
  array gives a code, then names for the codes after it (ISO 32000-1 §9.6.6.1), and a simple
  font's codes are 0 to 255. Each code was cut to 32 bits, so `4294967361` named code 65, and
  counting the names after a code near 2³², `-1` among them, overflowed: a panic in a build with
  overflow checks, names wrapped onto codes 0, 1, … in one without. A code outside 0 to 255 now
  names nothing until the next one. Text extraction, Type 3 glyphs and the rasterizer's glyph
  names all read the array this way.
- **An XObject whose `/Subtype` is an indirect object is read as its kind.** A Form XObject
  whose `/Subtype` is an indirect reference, as ISO 32000-1 §7.3.10 allows any value to be, was
  not interpreted: its text was lost, it counted as an image in `image_coverage`, `render_page`
  did not paint it and the images inside it were not extracted. An image XObject written that
  way was neither extracted nor painted. The `/Subtype` is resolved wherever an XObject's kind
  is decided.
- **A name a dictionary holds as an indirect object is read as that name.** A font's or a font
  file's `/Subtype`, an image's `/ColorSpace`, a font's `/BaseEncoding` and a strike-out
  annotation's `/Subtype` written as `N 0 R` were taken for "no name" -- a standard font lost
  its metrics, a composite font was read as a simple one -- although ISO 32000-1 §7.3.10 allows
  any object to be indirect and PDFium and pdf.js follow the reference. One document-level
  accessor now reads them all, the XObject `/Subtype` included.
- **.NET: `PageStats.LinkAnnotationsIncomplete` shows its documentation.** Its XML doc comment
  lacked the opening `<summary>`, so the build warned CS1570 and left the property's description
  out of the package's documentation file.

## 0.52.2 — 2026-11-03

### Changed

- **A table the page's layout suggests but whose cells are mostly empty is written as rows of
  text.** A chart's axis labels, a block diagram's boxes and a displayed equation come out of
  layout analysis as grids in which fewer than three in ten cells hold text and the top row
  does not name the columns; they are now one paragraph per row, with every cell's text kept,
  instead of a Markdown table of empty cells. A worksheet with a named header row and empty
  entries is still a table, and so is any table with a link in a cell.

### Fixed

- **A table ruled across, drawn in pieces, is found.** Word and some other producers draw a
  table's border as one filled rectangle per cell, with a joint a fraction of a point wide
  where two cells meet, so one rule reached table detection as several pieces and no rule
  spanned the table. Pieces of one line whose ends meet (within a point) are now one rule
  before the rules-only (booktabs-style) table path looks for tables, which recovers tables
  that came out as running text. A list of entries ruled off against page references is still
  a list, as it is for text-aligned tables.
  The band right above such a table can be its header even when it does not line up in
  columns by itself (a second header line with one cell, cells that span columns), and is no
  longer left outside the table as running text.

## 0.52.1 — 2026-11-03

### Fixed

- **A fixed-pitch flag the font's widths contradict is not believed.** Some producers (Skia-based
  exporters such as Google Docs and Chrome) write `FixedPitch` in the descriptor of every font
  they embed, proportional faces included, so whole pages of ordinary prose were written as
  fenced code blocks. A face whose declared glyph widths (`/Widths`, or a CIDFont's `/W`) fall in
  more than two groups is proportional whatever the flag says; one advance, or the two of a CJK
  face, still confirms it. MuPDF reads the same fonts as proportional.
- **A typewritten page is prose, not a code block.** When fixed-pitch runs carry nine tenths of a
  page's text there is nothing proportional to set a listing apart from, and the pitch is the
  page's typeface (a decree, a typed manuscript): the page is read as prose, its lines joined and
  a word hyphenated at the line end made whole again, as it was before 0.49.0. A page whose
  characters read as a program (symbols such as `{ } ; = /` at three in a hundred or more)
  stays a code block, and so does fixed-pitch text among proportional text.

## 0.52.0 — 2026-11-02

### Added

- **Breaking: link annotations come through to Markdown and HTML.** Text a URI link annotation
  covers is written as a link, `[label](uri)` in Markdown and `<a href>` in HTML, through
  reading order, right-to-left text and table cells; the label keeps its styling. A relative URI
  is resolved against the document's `/URI /Base` by RFC 3986. Only `http`, `https`, `ftp`,
  `mailto` and `tel` targets, and relative ones, become links; internal destinations and other
  actions stay plain text. One annotation over several words or lines is one link. A heading that
  holds a link is written plain apart from the link, as a heading without one is. Reading
  annotations is bounded (count, areas, URI length, geometry work and output size); when a bound
  is reached, or a link's text cannot be placed, the page reports
  `link_annotations_incomplete` (page JSON, `unpdf_page_stats`, .NET
  `PageStats.LinkAnnotationsIncomplete`, Python `get_page_stats`), and text is never lost.
  `InlineContent::Link` gains a `style` field: Rust code that builds or matches it exhaustively
  needs it. (#26, @erkurtharun)
- **A page reports the page-number text it leaves out.** `omitted_page_number_chars` counts the
  non-whitespace characters the margin page-number filters removed, decorations such as `Page`
  or dashes included (page JSON, `unpdf_page_stats`, .NET `PageStats.OmittedPageNumberChars`,
  Python `get_page_stats`). The fallback text path now removes page numbers as the main path
  does. (#25, @erkurtharun)

### Fixed

- **A rendered page counts only the text it could not show where it would show.** A glyph the
  renderer cannot draw is counted in `RasterGaps::text_runs` only when its declared font box,
  placed on the page, meets the raster and the active clip; with no usable box it is counted as
  before. Checking the clip is charged to the painting budget. A font is now looked up in the
  resources current when `Tf` set it; text in a clipping render mode that shows no glyph clips
  everything, as the text clip it builds is empty; and a missing glyph in render mode 7 is
  counted, as the clip it should add is lost. (#24, @erkurtharun)

## 0.51.0 — 2026-10-27

### Added

- **Breaking: a caller's budget bounds and stops the painting of a page.** The work of painting a
  page grows with its operations and what each covers, not with its pixels, and a caller could
  neither bound it nor stop it: a 1.8 KB page that fills itself 20,000 times paints for about two
  minutes at 150 dpi in a release build. `PdfParser::render_page_with(page, options, budget)` paints
  as `render_page` does, charging `budget` before each step an estimate of its work in pixels, which
  its documentation details. When the budget returns `Break`, painting stops before that step and
  the call returns the new `Error::RasterStopped` (`ErrorKind::RasterStopped`, 18 in the C ABI and
  the .NET and Python bindings); Rust code that matches `Error` or `ErrorKind` exhaustively needs
  the new arm. `render_page` paints what it painted before. (#23, @erkurtharun)
- **The C ABI and the bindings bound a page's painting too.** `unpdf_render_page` takes
  `"max_work"` in its options, the most work, in the pixels `render_page_with` charges, the
  page's painting may take; past it the call fails with `RasterStopped` (18). .NET:
  `RenderPageOptions.MaxWork`; Python: `render_page(..., max_work=N)`. Absent, painting is
  unbounded as before.

### Changed

- **Saving the graphics state no longer copies the clip.** `q`, and each Type 3 glyph, copied
  the clip's coverage mask, a byte for every pixel of the page; the saved states now share it
  until one changes it, and share the dash array too. (#23, @erkurtharun)
- **A JPEG 2000 codestream of another size than its image declares is no longer decoded before
  it is refused**, so an image cannot make its codec decode more samples than it declares.
  (#23, @erkurtharun)

### Fixed

- **A run the clip hides is not reported as unreadable.** A text run whose font could not be
  read was counted in `suppressed_text_runs` and `unreadable_fonts` even when the clipping path
  or the page box hid it entirely, so a page could report a loss of text it never shows. Only
  the runs the clip shows are counted now. (#21, @erkurtharun)
- **A code left out of a hidden run is not counted as undecoded.** `undecoded_text_codes` counted
  the codes of runs the clipping path or the page box hid entirely; like a run's suppression, it
  now counts only the runs the clip shows.

## 0.50.0 — 2026-10-24

### Changed

- **Faster text decoding.** The decoder's cache of `ToUnicode` maps handed out a copy of the map
  on every text-showing operator: one `String` per mapped code, for every `Tj` and `TJ`. The maps
  are now shared. opendataloader-bench converts in about a third of the time measured against
  the same build of 0.48.0 in the same session.

### Fixed

- **Only Arabic and Hebrew presentation forms are unfolded in right-to-left lines.** A line holding
  any right-to-left character was normalized whole (NFKC), so the other text on it changed too:
  `²` became `2`, `ﬁ` became `fi`, full-width letters became ASCII. Only the presentation forms
  (U+FB1D–U+FDFF, U+FE70–U+FEFF), which a font draws for shaped letters, are unfolded to their
  base letters now.
- **Right-to-left text reads in logical order wherever runs are joined.** A line of one run, a
  table cell and a table row written as text joined their runs in the order they stand on the
  page -- visual order, so Arabic and Hebrew came out reversed there while multi-run lines were
  reordered. All of them now go through the same reordering.
- **Text drawn only as a clipping path counts as shown once something is painted inside it.** In
  rendering mode 7 the glyphs paint nothing themselves but become the clip; an image or fill
  painted inside that clip shows through the letters (ISO 32000-1 §9.3.6). Such text was counted in
  `invisible_text_chars`, as if it were an OCR layer; it now counts as painted when something is
  painted before the graphics state that holds the clip is restored.
- **An OCR text layer is prose, not code.** A searchable scan's invisible text layer (rendering mode
  3) is drawn in the OCR engine's stand-in font, which Tesseract declares fixed-pitch, so whole
  scanned pages were written as fenced code blocks. Fixed-pitch text counts as preformatted only when
  it is painted.
- **Page rendering clips to text drawn in a clipping mode.** In rendering modes 4 to 7 the glyphs
  are added to the clipping path at the end of the text object (ISO 32000-1 §9.3.6), and what is
  painted afterwards shows only through them -- the way an image is set inside large letters. The
  renderer ignored this and painted the whole image or fill. Against MuPDF on such pages, the
  share of pixels that differ fell from 87.6% to 1.3% (glyph edges of the stand-in face).
- **A code a composite font's `ToUnicode` leaves out no longer reads as another code.** A
  `ToUnicode` that declares two-byte codes but maps none above `0xFF` cut the codes to one
  byte, so `<0200>` under `Identity-H` read as the character of `0x02`. When unpdf can split
  by its `/Encoding` (Identity, an embedded CMap or a predefined CMap it carries), a
  composite font's codes are now as long as that `/Encoding` makes them. A code the
  `ToUnicode` leaves out is read through the font's own data (its CID collection, embedded
  `cmap` or `/Encoding` CMap). One still without a character whose glyph advances is
  counted in the new `undecoded_text_codes` of `Page` and the page stats, or, in a run that
  gives no other text, makes the run `composite_unresolved` as before. A run that gives no
  text and holds no such code, as an empty string or one of zero-width codes only, is no
  longer `composite_unresolved`. (#20, @erkurtharun)

## 0.49.0 — 2026-10-24

### Added

- **Page statistics tell what a page's text is.** `invisible_text_chars` and
  `painted_text_chars` count the characters other than whitespace drawn in a rendering mode that
  paints nothing (3, or 7, which only adds to the clipping path) and in one that paints them:
  invisible text, as in the OCR layer of a searchable scan, is extracted although nothing on the
  page shows it, and is still counted when the OCR layer was dropped (`ocr_text_suppressed`).
  `margin_text_chars` counts the painted ones whose baseline is in the top or bottom tenth of the
  page as shown (its `/Rotate` applied), where a scan's running head or page number sits. `clipped_text_runs` counts text runs
  the clipping path or the page box hides entirely, whose text is left out; `blank_text_runs`,
  text runs that are only whitespace; `fill_op_count`, path-filling operators, as when glyphs are
  drawn as filled outlines. All are in `Page`, the JSON output and the page stats of the C ABI,
  .NET (`PageStats`) and Python bindings. (#13, @erkurtharun)
- **Breaking: preformatted text is a code block.** A block whose every line is set in a
  fixed-pitch font -- one whose descriptor declares FixedPitch (ISO 32000-1 §9.8.2), or the
  standard font Courier -- is now
  `Block::Code { content }`: its lines as printed, indented by their offset from the block's
  left edge, with no joining into prose. A line comment no longer swallows the next statement
  (`int a; // test int b;`). Markdown writes it as a fenced code block whose fence no backtick
  run in it can close, and Markdown clean-up leaves fenced code as it is; plain text carries its
  lines with no fence, and `Page::plain_text` now reads every block's text, code and raw blocks
  included. A fixed-pitch word inside a proportional line changes nothing. `Block` gains the
  variant, `TextSpan` gains `is_monospace`, and `BackendFontInfo` gains `fixed_pitch`.
  (based on #10, @LucaCiucci)

### Changed

- **Breaking: codes a font draws but gives no character have a reason of their own.** A Type 3
  font, or one that embeds its program, may leave a glyph without text on purpose: a `ToUnicode` that
  maps one code to a whole emoji cluster and leaves out the cluster's other glyphs, or a
  symbolic TrueType subset with no `/Encoding` and no `ToUnicode`. Such runs of control codes
  were reported as `binary_density`, the reason for a decode that came out as noise. They are
  now `TextSuppression::UnmappedCodes`, serialized as `unmapped_codes` in
  `Page::unreadable_fonts`, the `unpdf_page_stats` JSON, `PageStats.UnreadableFonts` in C# and
  `get_page_stats` in Python; they still count in `suppressed_text_runs`. Rust code that matches
  `TextSuppression` exhaustively needs the new arm, and a consumer that keyed on `binary_density`
  for these runs sees the new string. The text of such runs is still lost -- an embedded
  TrueType program's `post` names and `cmap` are not read. (#16, @erkurtharun)

### Fixed

- **Every package carries the third-party notices for the data it builds in.** Adobe's CMap
  CID-to-Unicode tables (`cmap-data/`), the Adobe Glyph List and the Core14 AFM widths are
  compiled into every build, and the Symbol and ZapfDingbats maps come from the Unicode
  Consortium's Adobe vendor mappings, but `THIRD-PARTY-NOTICES` named only PDFium's fonts and
  CMYK table. It now carries all of them, and it ships in every package: the npm package and
  the CLI and C-library archives of a GitHub release carried no notices at all (the archives
  no license text either), and the Python package's copy had fallen behind the root file.
  (#18, @erkurtharun)
- **A ligature glyph name in `/Differences` reads as its letters.** The Adobe Glyph List names a
  ligature by its components, joined by underscores (`f_t`, `T_h`) or as several code points after
  `uni` (`uni00660069`). Such a name mapped to nothing, so the code kept its base encoding's
  character: `The` read as `€e`, and `fi` dropped out. Each name now maps to the letters it joins,
  in text and in a standard font's widths. (#11, @erkurtharun)
- **A line shown a word at a time with em-wide spaces stays one paragraph.** A column gutter needs
  three lines of text on each side, but the words of one baseline that stood an em or more apart
  counted as lines of their own. A sentence in a CJK font whose space takes `/DW` 1000, shown one
  word per `Tj`, was cut at a space into two columns and read as two paragraphs. The lines beside
  a gutter are now counted by baseline. (#19, @erkurtharun)
- **Brackets in right-to-left text face the right way.** A right-to-left run is drawn with each
  mirrored character as its mirror image (UAX #9 rule L4), so a `(` written in Arabic or Hebrew
  text is painted as `)`. Reordering such a line back to logical order reversed the run but kept
  the painted characters, and `(12)` came out as `)12(`. Each character of a reversed run is
  mapped to its `Bidi_Mirroring_Glyph`. (#14, @erkurtharun)
- **A number set against its item's first word opens a list item.** A line reading `1.First item`,
  with no space between the number and the word (as LibreOffice prints a list whose number is
  followed by nothing), was not taken for a list item, so the items ran together into one
  paragraph. Such a number now opens an item when the word after it starts with a letter that
  is not lowercase (uppercase, or a caseless script such as Hangul) and runs on for at least
  one more letter; a number followed by a digit (`1.5cm`), a lowercase letter (`2.x`) or a
  single letter (`3.B`) still does not, so a wrapped line of prose stays in its paragraph.
  A number against a word at the start of a line that continues a sentence wrapped at the
  column edge stays in that sentence, as a dash there does. (#15, @erkurtharun)
- **A glyph drawn into a gap a run leaves for it reads where it is drawn.** A producer whose font
  lacks a glyph (LibreOffice for U+1D11E in Liberation Serif) leaves its advance blank in a TJ
  array and draws it in another font afterwards; the glyph read after the whole run. A run is split
  at a blank that a run drawn later on its baseline fills. (#17, @erkurtharun)
- **Superscripts and subscripts are kept in the model.** A run set no larger than nine tenths of
  its line and raised by a seventh of the line's size or lowered by a tenth -- within the six
  tenths a script may move, the same bounds the reading order folds a script line into its owner
  by -- carries `superscript` or `subscript` in its `TextStyle`, so the JSON output says which
  text is a footnote mark, an exponent or an index. Markdown writes a script's text as the
  line's, unmarked: a script is read off the geometry, not stated by the PDF, and `<sup>`/`<sub>`
  split words every reference reader extracts whole (`S<sub>K</sub>` for `SK`), which both public
  benchmarks score as lost text. (based on #12, @erkurtharun)
- **Struck text keeps its strike-out.** A run a `/StrikeOut` annotation covers (ISO 32000-1
  §12.5.6.10) is written struck through, and so is a run a rule is drawn through the way a
  strike-out is set: a sixth to a half of its size above the baseline, starting with its ink and
  ending with its ink or its trailing space, crossing no column gap. A rule that runs on past the
  text -- a chart's line through a label, a frame -- strikes nothing. Tagged PDF's
  `TextDecorationType` is not read. (based on #12, @erkurtharun)

## 0.48.0 — 2026-10-20

### Added

- **.NET: `UnpdfDocument.OpenFile` / `OpenBytes` and `PageCount`.** The same open-without-extracting
  path Python's `Document` has: opening reads the file's structure, the content is extracted the
  first time something asks for it, and `PageCount` (the page tree, whatever `ParseOptions` selects)
  and `RenderPage` need no extraction.

### Fixed

- **A predictor named by an indirect `/DecodeParms` is applied.** A stream whose `/DecodeParms`
  (or `/Filter`) is an indirect reference -- written that way by many producers -- never had its
  predictor undone, so a PNG-predicted image came out as its row differences: a figure drawn as
  diagonal edges on black. The references in a stream's filter entries are resolved when the
  document is loaded.

- **A large, flat image is no decompression bomb.** The ratio rule for inflated output (MuPDF's
  `fz_read_best`, 600 times for Flate past 100 MiB) refused a 142 MB plot that compresses 700
  times, and the picture was not drawn. An image stream that inflates to no more than its
  dimensions say (capped at 256 MiB, as MuPDF reads image streams bounded by their size, not
  their ratio) is not ratio-checked; a stream that inflates past it still is.

- **Color key masking.** An image's `/Mask` given as an array of sample ranges (ISO 32000-1
  §8.9.6.4) hides the pixels inside them; it was ignored, so a plot whose background is the key
  color covered what was under it.

- **`DeviceN` colors, PostScript tint transforms and gray JPEGs in a tint space.** A `DeviceN`
  space of several colorants, and a `Separation`/`DeviceN` whose tint transform is a PostScript
  calculator function (function type 4, ISO 32000-1 §7.10.5) -- the form layout programs write
  most -- were approximated as a tint from white to black. The calculator program is now run,
  so such colors, shadings and images come out in their alternate space. A `DCTDecode` gray
  image in a one-component space (a `Separation` such as `/Black`, or `DeviceGray` with
  `/Decode`) was shown with its samples as brightness, so a figure came out as its negative;
  its samples now go through the space. A sampled transform of several inputs is still
  approximated.

- **`DeviceCMYK` colors come out as they do on the press.** CMYK was converted by the naive
  complement (`R = (1 - C)(1 - K)`), which paints full cyan as (0, 255, 255), full magenta as
  (255, 0, 255) and a full black ink as pure black -- far more saturated than any reader of the
  same file shows. The conversion is now PDFium's: a 9 x 9 x 9 x 9 table of press colors (cyan
  (0, 174, 239), black ink (35, 31, 32)) interpolated between the nearest samples, for fills,
  strokes, shadings and CMYK images (in the rendered page and in extracted image resources).
  Against MuPDF's rendering of the 200 documents of a public benchmark the mean difference falls
  from 3.2 to 2.8 of 255.

- **A soft mask applies to a whole transparency group.** A Form XObject with a `/Group`
  painted while a soft mask is set was masked object by object, so a group whose own content
  sets `/SMask /None` (how a drop shadow is commonly built) lost the mask and came out as a
  hard dark block instead of a soft edge. The group is now painted on a layer and composited
  through the mask, and the mask starts at none inside it (ISO 32000-1 §11.6.6).

- **A CMYK JPEG is read as the ink amounts it holds, `/Decode` applied.** A four-component
  `DCTDecode` image was converted by the JPEG decoder as if its values were inverted ink and its
  `/Decode` array was ignored, so a YCCK photograph from a layout program (Adobe-marked, no
  `/Decode`) rendered nearly black while a file with `/Decode [1 0 1 0 1 0 1 0]` only came out
  right by accident. YCCK is now turned into CMYK the way libjpeg does, `/Decode` is applied,
  and the inks convert like every other CMYK source.

- **`Separation` colors come out in the color they stand for.** A color set in a `Separation`
  space (a spot ink such as a brand color) was read as a tint from white to black, so a spot
  green rendered black -- headings, rules, table headers and header bands lost their color in
  the rendered page. The tint is now mapped through the space's tint transform (sampled,
  exponential and stitching functions) into its alternate space (ISO 32000-1 §8.6.6.4), for
  fills, strokes, axial/radial shadings and images in such a space, and a `Separation` starts
  at full tint. A `DeviceN` space reads the same way.

- **A page's pictures keep their transparency when the image's own soft mask is a JPEG or has
  a size of its own.** An image's `/SMask` was applied only when it was a raw gray image of the
  picture's exact size; a mask coded as `DCTDecode` (what many PDF producers write for a cut-out
  photograph) or sampled at another resolution was dropped, so the part of the picture the mask
  hides was painted in full -- in the rendered page a product photo arrived with a solid black
  rectangle where its background should be transparent. The mask now covers the picture's
  square at any resolution (ISO 32000-1 §11.6.5.3).

## 0.47.0 — 2026-10-20

### Added

- **A document can be opened without extracting it.** `unpdf_open_file_with_options` /
  `unpdf_open_bytes_with_options` read the file's structure (and decrypt it with a `password`)
  and stop there; the content is extracted the first time something asks for it, with the
  options given at open. `unpdf_page_count` counts the pages in the page tree -- every page,
  whatever `pages` selects -- and needs no extraction, nor does `unpdf_render_page`.

- **A page is rendered with the blend modes it sets.** The `/BM` entry of an `/ExtGState`
  (a name, or an array of names of which the first one known applies) was ignored, so
  every paint covered what was under it: a `Multiply` highlight laid over text hid the text
  in the rendered page, which a reader of the image (OCR, a vision model) then could not
  read. Paths, glyphs, shadings, tiling patterns and images are drawn with the mode in force
  (ISO 32000-1 §11.3.5, all 16 modes, separable and non-separable), a form painted under a
  blend mode is blended as one group, and the mode is part of the saved graphics state.

- **A page is rendered with the soft masks it sets.** The `/SMask` entry of an `/ExtGState`
  was ignored, so what a mask hides was painted in full: a drop shadow that fades out was a
  solid block, a vignette or a feathered image edge was not feathered. The mask group is
  painted in the coordinate system in effect where the mask is set and read as luminosity
  over its `/BC` backdrop (black unless `/BC` has the components of the group's color space)
  or as alpha (ISO 32000-1 §11.6.5.2); what is painted afterwards is masked by it until
  `/SMask /None` or the end of the graphics state that set it. On hand-built pages the result
  matches MuPDF pixel for pixel. A mask whose group cannot be painted, or that names a
  `/TR` transfer function (not applied), is counted in the new `gaps.soft_masks`.

### Changed

- **Python: `Document` opens the PDF instead of extracting it**, so counting and rendering
  pages costs no extraction; an extraction error is raised by the first call that needs the
  content. `Document.page_count` is new. `get_page_count` reads the page tree instead of
  extracting the whole document (on a 199-page file it took as long as a full Markdown
  conversion), and counts every page whatever the `pages` option selects. `render_page`
  likewise opens the document only.

### Fixed

- **Python: a `Document` that fails to open no longer reports an error when it is collected.**
  `__del__` read a handle the failed constructor never set.

## 0.46.0 — 2026-10-15

### Added

- **Type 3 fonts are painted.** Text in a Type 3 font was left out of a rendered page and
  counted in `gaps.text_runs`; each glyph's procedure now runs where the glyph goes, in glyph
  space placed by the font's `/FontMatrix` -- an uncolored glyph (`d1`) in the color the text
  is shown in, a colored one (`d0`) in its own colors -- with the names it uses resolved in the
  font's `/Resources`. A code with no glyph procedure is still counted in `gaps.text_runs`.
  Content-stream operators ending in digits (`d0`, `d1`) are read as one operator.
- **Axial and radial shadings are painted.** `sh` and a fill or stroke in a shading pattern
  (`/PatternType 2`) were skipped by the renderer and counted in `gaps.shadings`; a type 2
  (axial) or type 3 (radial) shading is now painted, its colors from a sampled, exponential or
  stitching function (or an array of them), with `/Extend`, `/BBox` and the pattern's
  `/Matrix` (relative to the page's space, or the form's for a pattern a form uses). `gaps.shadings` now counts what is still not painted: mesh and function-based
  shadings, and a PostScript calculator function.
- **Tiling patterns are painted.** A fill, stroke or text in a tiling pattern
  (`/PatternType 1`) was left out and counted in `gaps.shadings`; the pattern's cell is now
  painted once at the resolution the page shows it with -- its content stream with the names
  it uses resolved in the pattern's `/Resources`, clipped to its `/BBox` -- and repeated at
  `/XStep`/`/YStep`, placed by its `/Matrix`. An uncolored pattern (`/PaintType 2`) paints its
  cell in the color given with it, in the base space of its `[/Pattern base]` color space,
  which was read as a tint before. As pdf.js does, what a cell paints past its step is cut off
  and a cell is at most 3000 pixels a side. A pattern nested more than three deep in its own
  cells is counted in `gaps.shadings`.
- **CCITT fax and JBIG2 images are decoded.** An image in `CCITTFaxDecode` or `JBIG2Decode` was
  not painted (counted in `gaps.images`) and came out of the resource inventory as undecoded
  bytes. Both are now decoded to the 1-bit samples the filter produces and read like any 1-bit
  image: painted (a stencil mask in the fill color) and re-encoded as PNG in the resource
  inventory. CCITT: Group 4, and Group 3 one- and two-dimensional, with its `/DecodeParms`
  (`/K`, `/Columns`, `/Rows`, `/BlackIs1`, `/EncodedByteAlign`, `/EndOfLine`, `/EndOfBlock`).
  JBIG2: the embedded stream with its `/JBIG2Globals`; a page declaring a size past the bound
  on images is refused before anything is allocated. Data that goes wrong partway keeps the
  rows decoded before it. Scanned documents commonly store their pages in one of these two.
- **JPEG 2000 images are painted.** An image in `JPXDecode` was counted in `gaps.images`; it is
  now decoded -- a JP2 file or a bare codestream, in the dictionary's `/ColorSpace` when it
  gives one and in the codestream's own otherwise, as ISO 32000-1 §8.9.5.3 has it. An alpha
  channel is dropped (`/SMaskInData` is not read), and a codestream of another size than the
  dictionary declares is still counted in `gaps.images`. The resource inventory hands JPEG 2000
  images on as `image/jp2`, as before.
- **Inline images are painted.** A page's `BI … ID … EI` image was skipped by the renderer
  and counted in `gaps.inline_images`; it is now read like an image XObject -- the
  abbreviated keys (`W`, `H`, `BPC`, `CS`, `F`, `DP`, `D`, `IM`) and filter names, a named
  color space from the page's resources, stencil masks -- and painted. `inline_images` now
  counts only inline images whose dictionary does not read; one in a codec or color space
  the renderer does not decode is counted in `images`, as an XObject image is. An `ID` written
  right after a dictionary value (`/F [/AHx]ID`) is recognized.

### Fixed

- **A transparency group is painted with the alpha it is drawn with.** A Form XObject with
  `/Group <</S /Transparency>>` was painted as if its content were the page's, so an alpha the
  group set inside itself undid the one it was drawn with -- a full-page photo placed at 10%
  opacity, whose form resets the alpha to 1, came out at full strength over the text. A group
  drawn with an alpha below 1 is now painted on a layer of its own and composited with that
  alpha (ISO 32000-1 §11.6.6), as MuPDF and pdf.js paint it; inside, the alpha starts at 1.
  Blend modes and soft masks are still not applied.
- **Text in a pattern color is painted, or reported.** A glyph filled or stroked with a pattern
  was left out of a rendered page without being counted anywhere. Text in a shading pattern is
  now painted in the pattern's colors, placed as for a path; text in a pattern this does not
  paint is counted in `gaps.shadings`, once per text run.
- **An image no longer decodes to many times its stream's size.** A sample stream is bounded,
  but a pixel costs more than a sample -- a 1-bit palette image becomes 24 bits of RGB, and 32
  of RGBA when a page is rendered -- so an image within the stream limit could still ask for
  tens of gigabytes. An image wider or taller than 131 071 pixels, or whose decoded pixels
  would pass 4 GiB, is now not decoded (as PDFium bounds an image), when its resource is
  converted to PNG and when a page is rendered; a JPEG is not decoded past the size its image
  dictionary declares.

### Changed

- Requires `unparser-shared` 0.12: a cell span past HTML's bounds (1000 columns, 65 534
  rows) is read as the bound when a table is laid out.

## 0.45.0 — 2026-10-15

### Changed

- Requires `unparser-shared` 0.11.

### Fixed

- **An octal escape past `\377` in a string no longer overflows.** A literal string's `\ddd`
  whose value passes 255 (`\777`) overflowed a byte while it was read -- a panic in a build with
  overflow checks, such as a Rust consumer's debug build. Its low byte is kept, as ISO 32000-1
  §7.3.4.2 says. And in a content stream, `\8` and `\9` were read as bytes 8 and 9; they are
  no escapes, so the digit is kept, as the object parser already did. Found by the fuzzer.
- **A decompression bomb is refused instead of exhausting memory.** A `FlateDecode`, `LZWDecode`
  or `RunLengthDecode` stream was decoded to its end however far it expanded: a few hundred
  kilobytes of deflated zeros allocated gigabytes, and the process (the host application, for
  the bindings) was killed. Past 100 MiB, a filter's output may now be at most 600 times its
  input (400 for LZW) -- MuPDF's rule -- and no stream passes 1 GiB (PDFium's limit); past them
  the stream fails with a parse error, also on the partial-recovery path for damaged Flate
  data. A blank image mask that compresses a thousandfold still decodes under the 100 MiB grace.
- **A predictor with an out-of-range `/Columns` or `/Colors` no longer overflows or
  over-allocates.** A negative or huge count overflowed the row length (a panic with overflow
  checks), and an empty stream with a huge `/Columns` allocated a row buffer of that size. Such
  data is now returned undecoded, as for an unknown predictor.

## 0.44.0 — 2026-10-14

### Removed

- **`TableFallback::Ascii` is gone** (Rust `TableFallback::Ascii`, CLI `--table-mode ascii`, C and
  Python `"table_fallback": "ascii"`, .NET `TableFallback.Ascii`). It was offered on every surface
  but no renderer drew it: a table rendered with it came out as the Markdown table, byte for byte.
  Use `Markdown` (the default) or `Html`; the C, Python and .NET option payloads now refuse
  `"ascii"` with an invalid-argument error instead of ignoring it.

### Fixed

- **A superscript or subscript in lines set across the page stays on its line.** Lines that run
  across a page above its columns (an abstract over a two-column body, a displayed formula) are
  read one band at a time, and a script raised or lowered off its line's baseline was a band of
  its own — so `mol⁻¹` came out as the line above, then `1` as a paragraph of its own, then
  `methane formed mol , for …`, and an exponent such as `[0, 1]ᵈ` or `e⁻⁽ˣ²⁺…⁾` was pulled out
  of its formula. A script is now joined to the line it belongs to whichever region it falls in.
- **A large title over columns no longer pulls their first rows into its line.** Reading regions
  were found from each run's box placed below its baseline instead of around its letters. For
  body text the offset is the same on every line and changed nothing; for a display title the
  box reached as far below the title as the title is tall, over the first rows of the columns
  under it, which were then read across both columns before the columns split.
- **A line centred over columns is read before them.** A byline or subtitle centred under a
  title, standing over the middle column only and so close above the columns that no space
  sets it apart, was read as that column's first line — after the whole first column. A line
  centred on the region and standing above where every column begins is now read on its own,
  before the columns; a column's own first line, which starts at its column's edge, is not.
- **Two labels at the ends of a band drawn without column rules stay in their columns.** A row
  drawn as one band under a row ruled cell by cell -- a register map's `bit 7` at its start and
  `bit 0` at its end -- was read as one merged cell, `bit 7 bit 0`: each empty position between
  the labels joined its neighbour, and one by one they carried one label into the other. Positions
  joined along a row now make one cell only while they hold one piece of text; with several, each
  label stays in the column it is drawn in.
- **Labels of neighbouring cells in a table set turned on the page stay apart.** Pieces of text
  turned on the page were joined along their baseline when they stood up to two font sizes apart,
  so the labels of neighbouring cells of a rotated table -- `AF15`, `AF14`, … `AF11`, a little over
  a font size apart -- became one label in one row, and the values of those rows moved into it.
  They now join only closer than the gap that separates a table's columns (0.8 of the font size),
  the same measure that splits a `TJ` array into cells.
- **A caption's subscript just above a table stays in the caption.** Text was placed in a ruled
  table's rows by its baseline, give or take two points, so a subscript lowered to within two points
  of the top rule -- `f` with `PCLK1` under it in `Table 59. SCL frequency (fPCLK1 = 50 MHz, …)` --
  was taken into the table's first cell. The caption kept a hole where it had been, and a page
  with a figure above could then be read as two columns cut through that hole: the caption's first
  half, the figure's labels, then the rest of the caption. A line of text is now placed in the row
  the middle of its main text's letters is in, its subscripts and superscripts with it -- so a
  label whose subscript dips below a row boundary is not divided between two rows either.
- **Text just inside a cell is placed in that cell.** A position within two points of a cell
  boundary was given to the first cell it was near, even when it lay inside the next one: a
  value starting just right of a column rule went into the column before it, a line just below a
  row boundary into the row above. The cell a position lies in now comes first; the tolerance
  only places text just outside every cell. With columns found correctly, an article set in
  columns inside a frame -- running text filling every column on every line -- is kept from being
  read as one record per line: lines that read as prose, column by column, are not records.
- **A title of two lines over columns is read as itself, and stacked column systems split
  where the gutter moves.** When a region's columns end or begin at a band of text set across
  them, the cut was chosen to leave the larger columns part, with at least three lines on the
  band's side — so a two-line title took the columns' first rows with it, and a line inside one
  column could be cut off as a "band". A band now has to cross the columns' gutter (or be a
  column system of its own with a different gutter), and may be two lines.
- **A table cell's text is escaped.** A Markdown table wrote each cell's text as it was, so a
  `|` in a cell ended the cell and shifted every value after it a column to the right, and a
  `*` or `_` started emphasis. Cells are now escaped like paragraphs (`escape_special_chars`),
  `|` included. In an HTML table (`TableFallback::Html`) a cell's `&`, `<` and `>` were written
  as markup; they are now character references.
- **Text that a Markdown reader would take for HTML stays text.** With `escape_special_chars`
  on, a `<` that can open a tag or an autolink (`Vec<String>`, `<b>`) and a `&` that starts a
  character reference (`AT&amp;T`) are escaped, in paragraphs and table cells alike; written
  bare, `Vec<String>` showed as `Vec` and `<b>` turned the rest of the line bold.
- **A paragraph whose text starts like a list item, a heading or a quote stays a paragraph.**
  With `escape_special_chars` on (the default), a paragraph the layout did not take for a list
  or a heading but whose text begins `1. `, `* `, `- `, `# ` or `> ` -- a date such as
  `2024. 10. 14`, a note starting with an asterisk -- was written as is and read as a list item,
  a heading or a block quote. The marker is now escaped (`1\.`, `\*`, `\#`, …) at the start of
  each of its lines, as it is for a list item's text after its own marker; a heading's text is
  left as it is.
- **A table of two columns ruled only between them is read as a table.** Ruling-line detection
  needed two rules down a table, so a table drawn with one rule between a narrow label column and
  a wide column of lists -- and rules between its rows running out to its sides, no frame -- came
  out as prose: the labels in one run, the lists in another, which list belonged to which label
  lost. Where the rules between the rows end bounds the table as a frame would, as it already did
  for tables of more columns; one rule each way, crossing, is still no table.
- **A bar drawn with a wide pen is no table rule.** A chart's bars set in a table's cells, each a
  single stroke a few points wide, were taken for rules between rows: every row was split in two
  and the values beside the bars were scattered. A stroke wider than a rule (3 points on the page,
  the same limit as for a rule drawn as a filled rectangle) is now a filled area, and an area's
  edge bounds a row only when it spans a cell -- a bar starts at its cell's rule and stops at its
  value.

### Documentation

- **What a Markdown table does with merged cells, and how to keep them.** Markdown has no row or
  column spans: with the default table fallback a merged cell's text is in the first position it
  covers, so a value spanning Min, Typ and Max reads as a Min. The table fallback's documentation
  (Rust, .NET, Python) now says so, and that the HTML fallback keeps `rowspan` and `colspan`.

## 0.43.0 — 2026-10-13

### Fixed

- **A table ruled without a frame keeps its outer columns when its rules are drawn cell by
  cell.** A table whose rules run between its cells and past the outer columns, with no frame
  on the sides, is bounded by its rules' ends. That was decided by whether every rule overhangs
  the outer column rules — and a rule drawn in pieces, one per cell, has pieces starting at
  every column rule, none of which but the first overhangs. The first and last columns then
  fell out of the table: their header cells were appended to the text above, their data cells
  became a second table or loose text. A rule is now what is drawn along one line, however
  many pieces it is drawn in; a rule may also stop at a column rule (the edge of a label that
  spans rows in the open column).
- **A Markdown table with merged cells keeps every row as wide as the table.** A row holding a
  cell that spans columns, or a row under a cell spanning rows, was written with fewer cells
  than the header, so the values after the merge shifted out from under their headings. The
  merged cell's text is now in the position it starts at and the positions it covers are
  empty, as in `Table::to_csv`.

- **Text turned on the page is read along its own baseline.** A run set to read up the page
  (a chart's axis labels, a table's turned column heads, an identifier stamped up the margin)
  or upside down was grouped into lines by its glyphs' height on the page, like text read left
  to right: date labels drawn a few glyphs at a time came out as every label's first piece on
  one line and every label's next piece on the next (`0 0 0 … 201 201 201 …`). The pieces of a
  rotated line are now joined in the order they are read, word spaces kept, and the line is a
  line of its own — never merged into the text read left to right beside it, and never taken
  for a heading. A row of labels turned the same way reads left to right as one line.

- **Two columns under a short running head are read one after the other.** A running head
  centred over the gutter, or the first half of a running foot, is as narrow as a column's
  line, so it closed the gutter on its own line where only wide lines had been expected to: the
  page was read line by line across both columns (or its first lines were). A gutter is now also
  found past at most two lines that reach well across it, and those lines are read as bands of
  their own.

- **A word gap made with character spacing on a two-letter string is a space.** Some producers
  draw the letters either side of a word gap as one string and open them with a wide `Tc`
  (`ability and` drawn as `…abilit`, `ya`, `nd…`); the string showed no room between letters but
  its `Tc`, so the gap was read as letter spacing (`abilityand`, `athird`). A run whose letter
  room exceeds that of the runs of two letters or more beside it, by a word gap, now has its
  letters spaced. A letter-spaced heading — the same spacing throughout, or small capitals after
  a larger initial — stays one word.

### Changed

- **Breaking: `TextSpan` has `direction` and `letter_spacing` fields** — the direction its baseline runs on the page,
  a unit vector (`TextSpan::LEFT_TO_RIGHT` for most text; `TextSpan::is_rotated`). A rotated
  span is one joined line, placed by the box it covers: `x` and `width` are its horizontal
  extent and `y` is where its reading starts. `letter_spacing` is the room between two letters
  of a word in the run, in thousandths of an em. Code building `TextSpan` with a struct literal
  needs the fields (or `TextSpan::new`, which sets them).
- **Merged cells of a ruled table are reported.** A cell with nothing drawn along an edge its
  neighbours are ruled at — a header over two columns, a row label over three rows — is one
  cell with `rowspan`/`colspan` (JSON, and an HTML table under `TableFallback::Html`), its text
  read in one piece (`구 분`, not `구` | `분`). Before, each position was a cell of its own and a
  label set across a missing rule was split between them. Shading counts as drawn (a banded
  table's rows stay rows), and two pieces of text that stand apart — two labels centred in their
  own columns of one header band, a label on each row of a box of row labels — stay two cells;
  an empty position between two labels joins one of them.
  In Markdown a merged cell's text is in the first position it covers.
- **A table ruled above, under its header and below, but not between its body rows, has a row
  per record.** Its grid had one body row, so every value of a column came out in one cell. A
  row under the first is divided into its lines when it has three lines or more and three
  columns or more hold text, each with a line on two thirds of the row's lines or more. Two lists
  side by side in one ruled row, and a cell wrapping over several lines beside short ones, are
  left as one row.

## 0.42.0 — 2026-10-13

### Added

- **A document whose cross-reference table cannot be used is read from its objects.** A file
  cut short (no `startxref`), a table whose offsets point where its objects are not (a bad
  save), or a damaged cross-reference stream used to fail outright with `PdfParse`. The table
  is now rebuilt by scanning the file for its objects — objects packed in object streams
  included — with the catalog taken from the trailers, or found by its `/Type` when none
  survives. The rebuild is reported: `ExtractionQuality::xref_reconstructed` (C#
  `XrefReconstructed`, Python `xref_reconstructed`), with a warning message, and
  `DocumentIntegrity::xref_reconstructed` (a new field — breaking for struct literals). On 400
  randomly damaged copies of four documents, 196 failed to open before and 25 do now; those 25
  lost the object stream holding their catalog and page tree.

- **AES-256 encrypted documents open** — the standard security handler's revision 6 (ISO
  32000-2, the encryption of PDF 2.0 and Acrobat's default) and revision 5. They used to be
  refused as `UnsupportedVersion`. Both the user and the owner password open them; the empty
  user password is tried first, as before.

### Fixed

- **An encryption dictionary written into the trailer is read.** `/Encrypt` may be the
  dictionary itself rather than a reference to it — MuPDF writes it that way — and such a
  document was refused as having an unparsable encryption dictionary, at every revision.
- **An encryption dictionary whose `/Length` is outside 40–128 bits no longer panics.** A zero
  length made RC4 refuse an empty key with a panic, and a length past 128 bits sliced past the
  hash; such a document now simply fails to authenticate.
- **A cross-reference chain whose `/Prev` leads back to a section already read no longer loops
  forever.**

- **A `Tf` without operands no longer panics.** The font operator read its operand by index, so
  a content stream with a bare `Tf` crashed parsing (index out of bounds) — the CLI exited and a
  Rust caller's process went with it. Every content operator is now tested with missing and
  mistyped operands, in and out of a text object, through parsing, Markdown and page
  rasterization, and the text after the bad operator still comes out.
- **Justified columns set close together are read as columns.** Where a run ends in a space,
  its ink was taken to end a quarter em before its advance does — but a justified line's last
  space carries the line's word spacing (`Tw`) too, and can be several times that. Lines of a
  left column then reached into a gutter narrower than that space, and the page was read across
  both columns. A run's ink now ends where its last inked glyph does, as measured
  (`TextSpan::ink_width`); the estimate remains for widths that were not measured.
- **A dash that opens the next line of a broken sentence stays text.** `51 – 99 staff` broken
  after `51`, or `earns on average –$10,000` broken before the amount, put the dash at the start
  of a line, and the line became a list item — the dash turned into a bullet and a minus sign
  was lost. A line opening with a dash continues the sentence when the line before runs to the
  column's edge and ends without closing a sentence or clause.
- **Words separated by character spacing are separated in the text.** A producer may make the
  gap between words with character spacing (`Tc`) that the adjustments inside each word take
  back; only adjustments were read as gaps, so such a line came out as one word
  (`butthesecondonegivestheright`). The gap after a glyph now counts its character spacing as
  well as the adjustments, and adjustments in a row add up to one gap. Spaced-out punctuation
  (a contents leader's dots) stays one run.
- **A page number in the page's own margin is left out even when it is not at the very
  edge.** Bare numbers were dropped only within 5% of the page's top or bottom; a folio set
  higher, as most are, stayed in the text. A bare number that is the page's last (or first)
  line within its bottom 15% (top 10%), alone on its baseline or set well apart from a running
  title, is now taken for a page number.

### Changed

- **The `Standard` cleanup keeps lines that hold only a number.** It removed every such line as
  a page number, judged by its text alone — chart values and table numbers set as lines of their
  own went with them (127 lines in 53 of 200 benchmark documents, 125 of them content). Page
  numbers are left out by where they sit before rendering (see Fixed); text-only removal remains
  in `Aggressive` (`CleanupOptions::remove_page_numbers`).
- **Breaking: `parser::TextSpan` gains `ink_width: Option<f32>`** (where its inked glyphs end,
  see Fixed). Code that builds a `TextSpan` with a struct literal adds the field (`None` when
  unknown).
- **The CLI checks for a newer release at most once a day, and can be told not to.** Every
  command used to ask GitHub and wait up to half a second for the answer, and nothing turned it
  off. The answer is now cached for a day, so the other runs make no request and wait for
  nothing, and no check is made with `--no-update-check`, with `UNPDF_NO_UPDATE_CHECK=1`
  or `UNPARSER_NO_UPDATE_CHECK=1` set, in CI (`CI` set), or when stderr is not a terminal.
  The README states what the CLI sends over the network.

## 0.41.0 — 2026-10-12

### Added

- .NET `ParseOptions` gains `Pages` and the AI pass's settings — `AiBaseUrl`, `AiApiKey`,
  `AiModel` and `AiImageScope` (a new `AiImageScope` enum). The C ABI's parse options took
  all five, and Python reached them through its options dict; .NET had no way to set them.

- `render::BlockRenderer` renders single blocks to Markdown without a document, for a
  caller that drives its own page loop — what `StreamingRenderer::render_block_after` was
  used for, without building an empty `Document` to construct a `StreamingRenderer`.

### Changed

- **Breaking: `StreamingRenderer::new` returns `Result`.** It checks
  `RenderOptions::page_selection` against the document before yielding anything and fails
  with `PageOutOfRange` / `InvalidPageRange` as `to_markdown` does. A selection naming a page
  the document lacks used to yield a document with no pages.
- **Breaking: `StreamingRenderer::render_block_public` and
  `StreamingRenderer::render_block_after` move to `BlockRenderer`** (as `render_block` and
  `render_block_after`).

### Removed

- **Breaking: `RenderOptions::image_dir`, `RenderOptions::with_image_dir` and
  `Unpdf::with_image_dir`.** Documented as the directory extracted images are saved to, the
  setting was accepted and never acted on: rendering writes no files, so a caller following the
  crate's own example got Markdown whose image links pointed at nothing. Extracted images are
  `Document::resources()` (with `ParseOptions::with_resources(true)`), for the caller to write
  where it wants; the CLI's `--image-dir` is unchanged.
- **Breaking: `PageStreamOptions::flush_resources_to`.** Documented as writing each page's
  images to a directory as soon as it was parsed, it was never implemented, and nothing set it.

### Fixed

- **`render::to_text` renders the pages `RenderOptions::page_selection` selects**, and
  rejects a selection naming a missing page as `to_markdown` does. It read only the cleanup
  setting and always rendered every page, so `unpdf::to_text(path, &options)` with a page
  selection returned the whole document. `unpdf::to_text` and
  `unpdf::to_markdown_with_options` now also parse only the selected pages.
- **`PageStreamOptions::window_size` bounds a parallel run.** It is the most pages that may be
  parsing, or parsed and waiting for an earlier page, at once, and nothing enforced it: a slow
  early page let every later page finish and pile up in memory behind it. Pages are now handed
  out in order as places in the window free up. The CLI's `--window` takes effect for the first
  time.

- **Two columns set close together are read as two columns.** A gutter had to be at least as
  wide as the body type (and 8 pt) to be found, and the same width decided how far apart two
  runs of text could be and still join into one line — so across a gutter narrower than an em,
  each line of the left column joined the line beside it and the page was read line by line
  across both columns. A gutter is now found from half an em, and a side's own lines still join
  across a full em of word space.
- Where a line ends is where its ink ends: a trailing space no longer extends a column's line
  toward the next column, which closed narrow gutters beside headings that wrap.

## 0.40.0 — 2026-10-12

### Changed

- **A table-of-contents line is read as printed** — `Methods ........ 12` keeps its leader and
  its page number. Layout analysis used to drop every leader that came as a fragment of its own
  and turn the page number after it into `(p.12)`, whatever the cleanup settings; leaders set any
  other way (inside the title's fragment, spaced out `. . .`, the `…` character) were kept or
  half-removed depending on how the line had been joined. Rewriting leaders is now only the
  cleanup's `remove_toc`, which the `Aggressive` preset turns on and `Standard` no longer does.

### Fixed

- Each entry of a table of contents is its own paragraph. Entries set at the body's line pitch
  were joined into one paragraph; an entry now ends at its page reference (a leader — four dots
  or more, or three spaced out — then a page number or a roman numeral), and an entry wrapped
  onto a second line stays whole.
- A contents page read as a table no longer ends its title cells with the dot leader: a leader at
  either edge of a cell is trimmed, as the column boundary is what joins a title to its page.
- A table cell padded with trailing spaces to a fixed width is no longer moved into the next
  column when it starts just short of the boundary: how far it runs past the boundary is
  measured to the end of its ink, as the column-text rule already measures it.

## 0.39.0 — 2026-10-12

### Added

- **Every rendering setting from the bindings.** .NET `MarkdownOptions` gains `ImagePathPrefix`,
  `TableFallback` (`Markdown` · `Html` · `Ascii`), `MaxHeadingLevel`, `PreserveLineBreaks`,
  `ListMarker`, `Cleanup` (a `CleanupPreset`, or `null` for none), `LineWidth` and `Pages`;
  Python `to_markdown` takes `render_options`, a dict of the same settings. Both render through
  `unpdf_to_markdown_with_options`, so every setting reaches the library — they previously
  reached four.
- The options JSON of `unpdf_to_markdown_with_options` takes `list_marker` (one character) and
  `"cleanup_preset": "none"`, which turns the cleanup off; it is on by default, and no value
  could turn it off before.

### Changed

- **Breaking (Python): `to_markdown(source, options=None, render_options=None)`.** The `flags`
  argument and the `UNPDF_FLAG_*` constants are gone; the settings they selected are
  `render_options` keys: `UNPDF_FLAG_FRONTMATTER` → `{"include_frontmatter": True}`,
  `UNPDF_FLAG_PAGE_MARKERS` → `{"page_markers": "comment"}`, `UNPDF_FLAG_REFINE` →
  `{"refine": True}`, `UNPDF_FLAG_NO_ESCAPE` → `{"escape_special_chars": False}`.
- .NET `PageToMarkdown(n, options)` renders page `n` of the document with every option, where it
  rendered the page alone with four; the frontmatter it writes now carries the document's
  metadata.

- **Breaking: an option the library does not know is an error.** The options JSON of
  `unpdf_parse_*_with_options` and `unpdf_to_markdown_with_options` ignored keys outside its
  schema, so a misspelled option (`extract_resource`) quietly kept its default. Such a key now
  fails with `UNPDF_ERROR_INVALID_ARGUMENT` and a message naming it — Python raises
  `UnpdfError` with `ErrorKind.INVALID_ARGUMENT`. The schema no longer depends on the build:
  in a build without the `refine` or `ai` feature, `"refine": true`, `ai_refine` and the
  `ai_*` parse fields fail with a message naming the missing feature instead of being
  ignored, and so does `UNPDF_FLAG_REFINE`. Published builds include both features.
- **Breaking: a flag bit the library does not define is an error.** `unpdf_to_markdown` and
  `unpdf_page_to_markdown` ignored bits outside `UNPDF_FLAG_*`; they now fail with
  `UNPDF_ERROR_INVALID_ARGUMENT`. The retired bit 4 is still accepted and does nothing.

### Fixed

- **`Document::get_page(n)` finds page `n`.** It returned the `n`-th page held, so in a document
  parsed with a page selection, or leniently past a page that failed, it returned another page
  or none — and `unpdf_page_to_markdown` rendered or refused the wrong page with it.
- **A page selection naming pages the document does not have fails.** Parsing with
  `ParseOptions::pages` and rendering with `RenderOptions::page_selection` produced an empty
  document or an empty render for a page outside the document, and nothing said so. A listed
  page the document does not have, or a range none of its pages fall in, is now
  `Error::PageOutOfRange` (`UNPDF_ERROR_PAGE_OUT_OF_RANGE`), and a range that ends before it
  starts `Error::InvalidPageRange` (`UNPDF_ERROR_INVALID_PAGE_RANGE`) — in the Rust API, the
  C ABI's `pages` options and the bindings alike. `PageSelection::check` is the rule.
- **A header goes with the column whose text it stands over.** In tables with and without
  rules, a cell's text went to the column it starts in, moved to the next only when it started
  within a font size of the boundary. A header centred over figures set flush right starts in
  the channel before them, and further left than that when the figures are narrow
  (`Domestic` over `6,125`), so it was put in the column before, beside the header of that
  column. Text now goes with the column whose text, in the other rows, it lies over — counted
  by rows, so a header spanning both columns in a row of its own does not decide it, and
  measured to the end of its ink, so a cell padded with spaces does not reach into the next.
- **A column of figures set flush right is a column.** In a table without rules, columns were
  found where text starts on many rows; figures set flush right start wherever their width puts
  them (`2454` left of `958`), so their column was missed and the figures were run together
  with the names beside them. Cells whose right edges meet across the rows are now a column,
  bounded where the column before it ends, so a header starting left of the figures heads them.

## 0.38.0 — 2026-10-10

### Added

- **Tables as CSV from the bindings and the C ABI.** `unpdf_tables(doc, tsv)` returns every
  table as CSV (RFC 4180), or tab-separated, with the page it is on and its place there, as a
  JSON array of `{"page", "index", "text"}`; Python `get_tables()` / `Document.get_tables()` and
  .NET `UnpdfDocument.GetTables()` wrap it. For library users, `Document::tables()` lists the
  tables with their place — what `unpdf tables` writes.
- `Table::cell_columns()` — the grid column each cell starts in, one list per row, parallel to
  the row's cells: a merge is recorded once on the cell that owns it, so a cell's index in its
  row is not its column once a cell merged down from a row above sits to its left.

### Fixed

- **`Table::column_count()` counts every column.** It returned the first row's cell count, so a
  table whose first row merges across (`Region` beside `Sales` spanning two columns) reported
  fewer columns than it has. It is now the table's grid width.

- **A table to fill in is a table.** A table ruled only above and below, with a header naming
  its columns and entries in the first column while the others are left blank to write in
  (`Added cation | Relative Size …` over `K+`, `Na+`, `Check`), ran together as one bold line:
  only the header crossed into the blank column, so nothing showed it was a column. A header
  that divides into cells over rows of short entries that all stay left of that division is now
  read as the table's columns. Column gaps are also measured to the end of a cell's ink, not
  to the end of its trailing space.
- **Two titles of one size are not siblings when a table stands between them.** Lines of one
  size next to each other are taken for a run (a list, a large table column) and not made
  headings; with a table taken out of the text, the titles above and below it became
  neighbours and both lost their heading. Lines on either side of a table are no longer taken
  for neighbours.
- **A table whose cells wrap is one table, a row per row.** Without rules, two columns of
  wrapped cells side by side (an explanation and a benefit, each several lines) were read as two
  columns of running text: the table was split between them, or dropped as a two-column page,
  and each text line became a row of its own. When a header puts a short label over every column
  and the columns begin their cells on shared rows, the region is now one table, and the lines
  of each row are joined into its cells.
- **The body size is the size most text is set in.** Headings are measured against the body
  size, which was the size the most text pieces were set in — so a chart's many small labels,
  or the one or two titles left beside a table that holds the rest of the page, passed for the
  body. Sizes are now counted by characters, and a page whose tables hold all of its running
  text — nothing beside them runs to three lines — measures its body by the tables' text.
- **A table ruled only between its cells keeps its outer rows and columns.** Rules under the
  header, between rows and between columns, with no frame around them, made a grid of the inner
  cells only: the first column, the last column and the last row were left out of the table.
  Where every rule runs past the outermost rule across it, the rules' ends now bound the table.
- **A header standing above a table's top rule is its header row.** A table ruled under its
  header but not above it left the header line out. The line just above the top rule is now the
  table's first row when it is short labels over two columns or more, each within one column;
  a caption or title running across the columns stays out.
- **Shading drawn over shading of the same colour adds no rows.** A word processor shades a
  table cell and then shades each line of the cell's text again in the same colour; the inner
  shading's edges were taken for row boundaries, so a cell's second line became a row of its
  own and empty rows appeared between the real ones. A filled area inside another of the same
  colour now draws no edges.
- **A cell's text belongs to the column most of it lies in.** In a row without a rule between
  two columns, a label starting a few points before the boundary the rows below are ruled at
  was put in the column to its left, beside the label of that column.

## 0.37.0 — 2026-10-10

### Fixed

- **A ruled list of one column is a table.** A grid needed two columns, so a single ruled
  column of items ("#1: Recycle-Reuse-Reduce", "#2: …", each in a cell of its own) ran together
  as one paragraph. One column ruled into at least three rows, with one line in every cell, is
  now a table; two rows (a box with a title bar) and cells holding paragraphs still read as text.

- **A title set off by space is its own paragraph.** Whether a gap between two lines starts a
  new paragraph was judged against the page's average line spacing, and the largest spacings on
  a page — the jump over a figure, from the body to the footnotes — pulled that average so high
  that a title with twice the line pitch under it ran into the paragraph below. The typical
  spacing is now the median, and a gap half as wide again as the pitch of the lines around it
  (and at least twice the type size, so double spacing stays a pitch) starts a paragraph.
- **A line of bold capitals standing on its own is a heading at any length.** Bold capitals
  titled what follows only up to 40 characters, so that a bold capital sentence inside running
  text stays emphasis; set off as a paragraph of its own, a longer one
  ("ARE CIGARETTE SMOKERS HYPERBOLIC TIME DISCOUNTERS?") is now a heading too.

- **A title set in faux small capitals is a heading.** A word processor without a small-caps
  face sets each word's initial at the type size and the rest of the word as smaller capitals
  ("R" at 14 pt, "ECOLLECTION" at 11 pt). Averaged over its characters such a line measured as
  the smaller size — the body size, on many pages — so the title ran into the paragraph after
  it. A line of only capitals whose larger letters are word initials, each continued by the
  smaller capitals of the same word, is now measured at the size of its initials.

- **A heading wrapped over two lines stays a heading.** A line set larger than the body was not
  taken for a heading when a line of the same size sat next to it — the rule that keeps table
  cells and lists set large from becoming headings. A title broken across two lines ("… balance
  of wood pellets and" / "structure in Japan", "… Space Telescope" / "(SST).") and a title with
  its section number set as a separate line therefore came out as plain text. Lines that
  continue one another like a wrapped title — the second opening in lowercase or a bracket, or
  the first breaking after a word such as "and" or "of", the second no longer than the first —
  are no longer counted as siblings, and a section number set beside its title joins it.

## 0.36.0 — 2026-10-09

### Added

- **Tables as CSV.** `unpdf tables <file>` writes every table as CSV (RFC 4180) — to standard
  output, or one file per table with `-o DIR` (`p3-t1.csv`, …), tab-separated with `--tsv`,
  limited to `--pages`. A merged cell's text is in its top-left position and the positions it
  covers are empty, so every row has the same number of fields. The library side is
  `Table::to_csv()` and `Table::to_delimited(delimiter)`.
- **Tables ruled across but not down are read as tables.** A table with rules above, under
  its header and under its last row and no vertical rules (the usual way papers and reports
  set tables), or with a rule between every row, used to come out as running text. Rules that
  share one width now bound a table, the text inside divides it into columns, and a caption or
  paragraph between two such tables ends the first. A chart's gridlines, prose between two
  rules and a section heading under its own rule are not taken for tables.

### Fixed

- **Cells drawn in one text-showing operation are separate.** Producers that set a table
  row as a single `TJ` array, with the space between cells as one large adjustment, had the
  whole row read as one run of text with a space in it, so no column could be found. An
  adjustment of 0.8 em or more now ends the run, and the next part starts where it is drawn.
- **A highlight behind a line of a cell's text no longer splits the row.** In a table drawn
  with filled cells, a band shaded behind each line of a header cell added a row boundary per
  line, so a three-line header became three rows. A filled edge now counts as a row boundary
  only where it reaches a rule of the table.
- **A section heading is not a table's first or last row.** A line of one cell set larger
  than the table's text, or set out to the left of where its rows start, is no longer taken
  into a table it lines up with.

### Changed

- **Escaping can be turned off from C, C# and Python.** Escaping special Markdown characters
  is the default, and `UNPDF_FLAG_ESCAPE_SPECIAL` only ever asked for what was already on —
  so C#'s `EscapeSpecialChars = false` (its default) changed nothing. A new
  `UNPDF_FLAG_NO_ESCAPE` (32) turns escaping off; no flags means the library's defaults.
  `UNPDF_FLAG_ESCAPE_SPECIAL` is accepted and has no effect, and its bit is not reused.
  C#'s `EscapeSpecialChars` now defaults to `true`; Python takes the flag in `to_markdown(flags=...)`; setting it to `false` sends the new flag.

- Requires `unparser-shared` 0.6.

## 0.35.1 — 2026-10-09

### Fixed

- **Image descriptions, links and their targets can no longer break the Markdown.** An image's
  alt text was written verbatim into `![alt](...)`: a description with a blank line ended the
  paragraph and left the image as literal text plus a stray paragraph, and a `]` ended the alt
  text early. Link text was written verbatim too, so a `]` ended the link and `*` or `_` styled
  text the document did not style; a `"` in a link title ended the title. Alt text is now one
  line with link-text syntax escaped; link text gets the same escaping as other text, and its
  brackets and line breaks stay escaped even with `escape_special_chars` off; titles are
  escaped. A link or image target with a parenthesis that does not balance, a trailing
  backslash, a character reference or a line break now reads back as written. The batch and
  streaming writers share the same code, from `unparser-shared` 0.5.

## 0.35.0 — 2026-10-09

### Added

- **A page now says which fonts it could not read, and why.** `suppressed_text_runs` reported
  that text was dropped but not what dropped it. `Page::unreadable_fonts` lists, per page, one
  `UnreadableFont { name, reason, runs }` for each font and reason, in the order each first lost
  a run; `name` is the font's `/BaseFont` (its resource name when it has none), and the `runs`
  of a page's entries sum to its `suppressed_text_runs`. `reason` serializes as the stable
  string `composite_unresolved` (a Type0/CID font whose codes map to no text) or
  `binary_density` (a simple font whose decode was binary noise); consumers should treat any
  other value as a generic "unreadable". It is exposed as `unreadable_fonts` in the
  `unpdf_page_stats` JSON (always present, `[]` when empty), `PageStats.UnreadableFonts` in C#
  and `unreadable_fonts` in Python `get_page_stats`. `TextSuppression` now derives serde.

### Fixed

- **Composite fonts in vertical writing mode advance down the page.** Under a vertical CMap
  (a `-V` predefined name such as `UniJIS-UCS2-V`, `Identity-V`, or an embedded CMap with
  `/WMode 1`) text decoded but its advance was left unmeasured, so several strings shown in
  one text object overlapped at a single position and a column came out scrambled. The
  CIDFont's `/W2` (both the `c [w1y vx vy ...]` and `c_first c_last w1y vx vy` forms) and
  `/DW2` (default `[880 -1000]`) are now read, and showing a glyph moves the text position
  down by `w1y` (`ty = w1y x Tfs + Tc + Tw`; `Tz` does not apply) and places the glyph by
  its position vector (default `(w0 / 2, vy)`). `TJ` adjustments move the position along y
  in such a font. `GlyphAdvance` gains a `vertical` field with the displacement and
  position vector, and `PdfBackend::is_vertical_font` reports the writing mode. The page
  rasterizer follows the same advances and origins. A malformed `/W2` or `/DW2` keeps what
  was read before the fault and falls back to the defaults; horizontal fonts measure exactly
  as before. A vertical run's span is as wide as its widest glyph, and each string stays its
  own span at its own height; columns are not otherwise reordered.
- **A composite font whose `/Encoding` is an embedded CMap stream is read.** A Type 0 font may
  carry its CMap as a stream in the file instead of naming a predefined one. Only the name form
  was understood, so such a font without `/ToUnicode` extracted to no text, whatever the stream
  said. The stream is now parsed once into a single code-to-CID map that both text decoding and
  glyph widths use: its code space (so one- and two-byte codes split correctly), `cidrange` and
  `cidchar` entries, `/WMode`, and a `/UseCMap` chain (a predefined CMap such as `UniKS-UCS2-H`
  or `KSC-EUC-H`, `Identity-H`, or another stream; the chain depth is bounded). Codes resolve to
  text through the CIDFont's `/CIDSystemInfo` collection. A stream that is not a CMap, or a chain
  that loops, leaves the font unreadable and is reported through `suppressed_text_runs` and
  `unreadable_fonts` as before. A vertical embedded CMap reads; its advances are the vertical metrics below.
- **Text in a composite font whose CIDFont is written inline is no longer lost.** A Type 0
  font may give its descendant CIDFont as a dictionary inside `/DescendantFonts` instead of a
  reference to a separate object; both are valid, and ReportLab, for one, writes the inline
  form for its built-in CJK fonts. Only the reference was followed, so such a font's
  `/CIDSystemInfo`, widths, descriptor and embedded program were never found, and a font
  that relies on them — a non-embedded CJK font under a predefined CMap such as
  `UniKS-UCS2-H`, with no `/ToUnicode` — extracted to no text at all (reported only through
  `suppressed_text_runs`). It now reads in full.
- **A font written inline in a page's `/Font` resource is read.** A resource dictionary may
  hold a font dictionary as the value of its name instead of a reference to a separate object.
  Only references were followed, so such a font was never found: its text fell to a byte-wise
  reading with nothing reported — a Korean string under `UniKS-UCS2-H` came out as Latin-1
  mojibake, WinAnsi quotes and dashes disappeared, a `/ToUnicode` map was ignored — and its
  widths and declared weight were lost. Inline fonts now read like referenced ones, in a
  page's resources and in a Form XObject's, and two pages that each write their own inline
  `/F1` keep them apart.
- **Every Unicode predefined CMap decodes, and a malformed code costs only itself.**
  `/Encoding` names of the `UTF8` and `UTF32` forms (`UniJIS-UTF8-H`, `UniJISX0213-UTF32-V`,
  ...) now decode alongside `UCS2` and `UTF16`, in both writing modes; a Unicode CMap no longer
  needs the CIDFont's `/CIDSystemInfo` to be read. A lone surrogate or invalid sequence used to
  discard its whole string; now only that code is dropped.
- **Text under a predefined CMap advances by the font's declared widths.** Only `Identity-H`
  fonts were measured, so two strings shown in a row with a font under `UniKS-UCS2-H` or
  `KSC-EUC-H` were placed on top of each other and every run's width was a guess. Codes are now
  resolved to their CIDs through the CMap before `/W` is read (horizontal writing mode).
- **A line that opens with a negative number keeps its sign.** A dash at the start of a line
  was taken for a bullet whatever followed it, so a line such as `-0.2 4.5` — common where a
  statistical table is drawn as text lines — became a list item and lost its sign (`• 0.2 4.5`
  in text, `- 0.2 4.5` in Markdown). A hyphen-minus, minus sign, figure dash or en dash printed
  against a digit (`-0.2`, `−12`, `–3`) or a decimal point and a digit (`-.5`) is now read as
  the number's sign, in list detection, heading detection and the check that keeps a list from
  being read as a table — there also when the sign is drawn as a run of its own against the
  number. A dash followed by a space stays a list marker even before a number
  (`- 2023.1.12 …`), as does a dash glued to a word (`-item`). The standard cleanup no longer
  removes a negative number standing alone on its line (`-12`) as if it were a page number;
  a number set between dashes (`- 12 -`) still is.

## 0.34.1 — 2026-10-08

### Documentation

- **Benchmark results.** `docs/BENCHMARKS.md` reports the scores of the published package on
  opendataloader-bench (reading order, tables, headings) and olmOCR-Bench, measured with each
  benchmark's own evaluator, next to other engines' scores, with the commands to reproduce
  them. The README summarises the headline result. No library changes.

## 0.34.0 — 2026-10-07

### Fixed

- **Lines of Chinese, Japanese and Korean join without a space inside a word.** Every line
  break in a paragraph became a space, so a Korean word broken across lines at a syllable came
  out split (`둔 화`, `기준금리 를`). A break is now a space only where the source marks a word
  boundary — whitespace at the break; between two CJK ideographs or kana it is nothing, and
  between two Hangul syllables it is nothing when the paragraph shows its producer writing a
  space at the breaks that fall between words. Latin text is joined as before.
- **Korean in justified columns whose word gaps are drawn as moves joins inside a word too.**
  Such producers write no space at any break, so nothing above applied. A column that breaks
  lines at any syllable leaves each line less room than a syllable and a space; a line of it
  with less than most of a syllable's room — read off how far its word gaps were stretched —
  now joins the next line without a space. A block whose lines show room for whole words
  (a producer that breaks only between words) keeps every break spaced. On justified Korean
  reports about four in five of the breaks it joins are inside a word; a break between words
  with as little room is joined too, which no producer-independent evidence can tell apart.

- **Page numbers in a side margin are no longer read into the text.** A folio set on the
  outer edge of the page beside the text — not above or below it — shares a baseline with a
  body line and was read as part of it (`… 국내 46 경제는 …`), or stood as a paragraph of its
  own. A bare page number in a side margin, clear of all other text on the page and set no
  larger than it, is now dropped like one in the header or footer. A section number hanging
  beside its bold or larger heading stays, and so do line numbers down a margin.

- **Text set with a rise sits where it is drawn.** Extraction ignored `Ts`, so a superscript
  or subscript raised or lowered by the text rise was placed on its line's baseline; it is now
  placed where page rendering paints it.
- **Text in a horizontally scaled text matrix keeps its font size.** A matrix that narrows or
  widens glyphs — how some typesetters justify lines (`1.02 0 0 1 Tm`) or set condensed type
  — changed the size extraction read for the text by the horizontal factor; the size is now
  the matrix's vertical scale, as the glyphs' height is.
- **A bold title a point or so above the body size is a heading.** A line bold throughout
  set between the body size and a point and a half above it fell between the heading rules
  — too small to be a heading by size, too large for a bold title in the body face — and
  came out as bold text run into the next paragraph (`**Acknowledgements** We would …`).
- **Python: `UNPDF_LIB_PATH` naming no file is an error.** The binding fell back to its
  packaged library without a word when the variable pointed at a path that does not exist,
  so a mistyped path ran other code than the one asked for. Importing now raises `OSError`
  naming the path.
- **A musl-linked CLI updates itself to the musl build.** `update` chose its archive by OS
  and architecture alone, so a CLI built for musl (the one that runs on Alpine and other
  systems without glibc) replaced itself with the glibc build, which does not start there.
  It now asks for the `-musl` archive, and finds nothing rather than the glibc one when a
  release lacks it. A musl CLI of an earlier
  version still updates to the glibc build once; install this version over it by hand.
- **The C header declares the whole C ABI.** `unpdf_parse_file_with_options`,
  `unpdf_parse_bytes_with_options`, `unpdf_to_markdown_with_options` and `UNPDF_FLAG_REFINE`
  were exported but missing from the header, so a C caller could not reach them without
  declaring them by hand.

### Changed

- **The C header is `include/unpdf.h`** (was `bindings/unpdf.h`), and each release's prebuilt
  C-ABI archive (`libunpdf-<platform>-v<version>`) now carries it beside the library.
- **`TextSpan` has a `width_measured` field** — whether `width` is the run's advance from the
  font's glyph widths or an estimate from its characters. Code building `TextSpan` with a
  struct literal sets it.

## 0.33.1 — 2026-10-07

### Fixed

- **A chapter number set on its own line above the title is part of the heading.** Book
  layouts open a chapter with its number in a large face and the title on the line below; the
  number, too short to be a heading by itself, came out as a separate bold paragraph (`**4**`
  then `## Basis Fields`) or was lost. A section number alone on its line — `4`, `4.2`, `IV`,
  `A` — set at least as large as the heading just below it and close above it now opens that
  heading (`# 4 Basis Fields`).
- **Columns with a narrow gutter are read one at a time.** A page set in several columns with
  a gutter about a line high (magazines, small type) was read line by line across when one
  line of a column reached a point or two into the gutter — a justified line's measured
  width, or a width estimated from the font size. A column's right edge is now read a little
  way in when looking for a gutter, a fifth of the narrowest gutter that counts.
- **An outer column of a page in three or more columns is read on its own.** The gutter
  beside it leaves it well under the share of the region a column needs on each side of a
  gutter, so when a box or heading set across the other columns closed their gutters, the
  whole region was read line by line across. A gutter now also divides a column of text from
  a side that holds gutters of its own: the column at least six gutters wide, its lines
  filling it.
- **A line break is one space.** Text joined across lines kept the space a line ended or
  started with as well as the one standing for the break, doubling it (`III.  Regulatory`).

## 0.33.0 — 2026-10-07

### Added

- **Text in a font that is not embedded is rendered** (feature `standard-fonts`, on in the C
  ABI, .NET and Python packages). The standard 14 fonts, and system fonts a PDF names without
  embedding them (Arial, Times New Roman, Courier New, ...), are painted in a stand-in face of
  the same class — sans, serif or fixed-pitch, bold and italic as the font's name, `/Flags`
  and declared style say — fitted to the font's own widths. The faces are the 14 PDFium ships
  (BSD-3-Clause, notice in `assets/standard-fonts/LICENSE`); they add about 265 KB. Before,
  such text was left out and counted in `gaps.text_runs`.
- `RasteredPage::substituted_text_runs` — and `substituted_text_runs` in the C ABI's render
  report, `RenderedPage.substituted_text_runs` (Python) and `RenderedPage.SubstitutedTextRuns`
  (.NET): text runs painted in a stand-in face. Not a gap: the text is there, in a face that
  is not the page's own. A symbolic font of unknown design, or a composite font, that is not
  embedded still has no stand-in and is still a gap.

### Changed

- **The `raster` feature reads TrueType, OpenType and bare CFF programs with `skrifa`** (and its
  `read-fonts` PostScript reader) instead of `ttf-parser`, which is no longer maintained
  (RUSTSEC-2026-0192). Pages render the same.

## 0.32.0 — 2026-10-07

### Fixed

- **A font that declares itself italic is italic.** Italic was read from the font's name alone
  (`Italic`, `Oblique`), so `NimbusRomNo9L-ReguItal`, `GaramondPremrPro-It` or TeX's `CMTI10`
  and `CMMI10` came out upright. A font is now italic when its descriptor's `/ItalicAngle`
  leans by a degree or more or its `/Flags` set Italic (ISO 32000-1 §9.8.1); the name still
  counts.
- **Emphasis next to punctuation is emphasis.** A bold, italic or struck-through run that began
  or ended in punctuation and touched a letter or digit was written with its asterisks against
  the punctuation (`32*, s*`), which CommonMark does not read as emphasis — the asterisks showed
  as text. Such punctuation is now written outside the markers (`32, *s*`), and a run that is
  only punctuation there is written plain. Both `to_markdown` and the streaming renderer.

### Changed

- Requires `unparser-shared` 0.3 — the rule for where an emphasis delimiter may stand is now
  shared with the family's other Markdown writers.

## 0.31.0 — 2026-10-07

### Fixed

- **A font that declares itself bold is bold.** Bold was read from the font's name alone
  (`Bold`, `Black`, `Heavy`), so families that call their bold weight something else — URW's
  `NimbusRomNo9L-Medi`, TeX's `CMBX12` — came out as plain text, and their section titles were
  missed. A font is now bold when its descriptor's `/FontWeight` is 600 or more or its `/Flags`
  set ForceBold (ISO 32000-1 §9.8.1), or when its embedded program names a bold weight (a
  Type 1 program's `FontInfo /Weight`, a CFF program's `Weight`, a TrueType or OpenType
  program's OS/2 weight class); the name still counts.
- **A short bold line titling what follows is a heading.** A line in the body face's bold,
  at body size, a dozen words at most and not ending a sentence, standing between plain lines
  and followed by plain body text ("Procedure:", "Steps for Using the Microscope") now comes
  out as a heading. A bold line next to mostly-bold lines — a list of names, a bold paragraph,
  a contents page's entries — stays text.
- **Numbered titles with a separator after the number are headings.** "01 - Introduction",
  "02- Methods" and "3) Results" in the body face's bold are now recognised like "5. The
  dynamics"; a sentence that merely opens with a number still is not.

## 0.30.0 — 2026-10-07

### Fixed

- **Text in fonts that embed their program reads through the program's own encoding.** A font
  embedding a Type 1 program or a bare CFF one (`/FontFile3 /Type1C`) with no `/Encoding` now
  uses the program's built-in encoding, and an encoding dictionary with no `/BaseEncoding`
  applies its `/Differences` to it (ISO 32000-1 §9.6.6.1) — before, both fell back to
  StandardEncoding or a Latin-1 guess. A standard 14 font named without a program likewise
  takes its own built-in encoding as that base, so Symbol's and ZapfDingbats' codes keep their
  meaning under a `/Differences`-only encoding. TeX's fonts are the common case: they
  put ligatures, quotes and dashes at codes no Latin encoding has there, so `coefficient` came
  out as `coecient`, `“fair”` as `\fair"` and `23.5–54` as `23.5{54`; in their math fonts
  `ψ` came out as `Ã` and `−` as `¡`.
- **Every name in the Adobe Glyph List resolves.** Glyph names were looked up in a hand-kept
  subset of the list; `ff`, `ffi`, `ffl`, Greek letters and most of the other 4,000-odd names
  were missing, so a `/Differences` entry or a font program naming them lost the character.
  The list is now generated whole (`scripts/gen_agl.py`).

### Added

- **Rendering draws text in embedded Type 1 fonts.** `render_page` reads a font descriptor's
  `/FontFile` — the Type 1 program's cleartext and `eexec`-encrypted parts, binary or
  hexadecimal — and draws its charstrings: subroutines, accented characters (`seac`) and flex
  curves included. Codes select glyphs through `/Differences` names, the font's `/Encoding`, or
  the program's own encoding when the font names none. Text in such fonts was counted in
  `gaps.text_runs` and left out; it now paints like TrueType, OpenType and CFF text.

## 0.29.0 — 2026-10-07

### Fixed

- **Only what a page shows is its content.** Text, ruling lines and image coverage are now read
  through the page's crop box and its clipping paths, and a Form XObject's content is clipped to
  its `/BBox` (ISO 32000-1 §14.11.2, §8.5.4, §8.10.1). Text set outside them — the slug area of a
  print-ready page, the margin of a larger page placed onto a smaller one (where a notice or a
  stamp often sits), a form's content beyond its box — was extracted although no viewer shows
  it, and on such pages it joined the body text into spurious table rows. Running heads and page
  numbers are now looked for in the crop box's margins rather than the media box's.
- **Two columns of running text are no longer read as a table.** Table detection now consults
  the page's reading-order columns first: a candidate table whose rows reach across the gutter
  between two columns of running text is searched for tables column by column. Rows that are
  lines of running text — every space in them a word space, as when justification stretches word
  spaces past a cell gap, with any footnote mark set inside the line counted as part of it — no
  longer make a table either. Before, two justified columns whose
  lines are offset or whose words happen to line up came out as a two- to six-column table
  holding sentences out of order.
- **Column gutters are found in text drawn word by word.** The column tests measured blocks as
  if each were a line; a producer that positions justified text word by word leaves one block
  per word, so its columns were never recognised and were read across. Lines are now rebuilt
  from blocks before measuring them, a line drawn across both columns in pieces (a footnote)
  is recognised as crossing the gutter, every whitespace channel is tried rather than only the
  widest, and a figure's labels inside a column no longer keep it from counting as a column of
  text. Where a band set across the columns closes the gutter with too little space above it
  for a plain cut — a run of footnotes whose continuation lines are no wider than a column, a
  full-width table — the region is now cut where one part reads as two columns, instead of
  being read line by line across both.
- **Letters stacked down the margin are read on their own.** A thumb-index tab set as single
  letters down the page edge was read into the text beside it, splitting its paragraphs line by
  line. A narrow strip at the region's edge whose lines are not on the text's baselines is now a
  reading region of its own; list markers and line numbers, which sit on the text's baselines,
  stay with their lines.

### Changed

- `image_coverage` (page statistics) is now the share of the page's visible region (its crop
  box) that images show through, after clipping — not of the media box.

## 0.28.0 — 2026-10-06

### Added

- **Page rasterization** behind the new `raster` feature: `PdfParser::render_page(page,
  &RasterOptions { dpi, region })` paints a page to RGBA (`RasteredPage::to_png` for a PNG). The
  page is painted from the same content interpretation text extraction reads — the same page
  tree, page box, `/Rotate` and form handling — so the page rendered is the page extracted, and
  text advances by the same widths extraction measures with. `region` is the crop box (what a
  viewer shows, the default) or the whole media box. Painted: text in embedded TrueType,
  OpenType and CFF fonts — simple fonts through their encoding, glyph names or symbolic cmap,
  composite fonts under `Identity-H`/`-V` through `CIDToGIDMap` or the CFF charset — in fill,
  stroke and invisible render modes; paths (lines, curves, rectangles) filled and stroked with
  width, caps, joins and dashes; clipping; colors in the device spaces, indexed spaces and
  named color spaces; `ExtGState` line width and opacity; images — Flate-family samples and
  JPEG (DCT) — with soft masks and stencil masks, averaged down when drawn much smaller than
  their samples. What is not painted yet is counted in `RasteredPage::gaps` by reason (text in
  fonts that are not embedded or are Type 1 or Type 3, images in other codecs, inline images,
  shadings, undecodable content streams), and the rest of the page is still painted. Off by
  default; pure Rust (`tiny-skia`, `ttf-parser`, `zune-jpeg`).
- **Rendering through the C ABI and the bindings.** `unpdf_render_page(doc, page, options_json,
  &len, &info)` returns the page as a PNG and a JSON report (size and gaps). The document
  handle now keeps the parser that read the document, so pages render without reading the file
  again; the `ffi` feature includes `raster`. .NET: `UnpdfDocument.RenderPage(page, options)`
  → `RenderedPage { Png, Width, Height, Gaps }`. Python: `unpdf.Document(source)` keeps a
  document open for `render_page` and `get_page_stats`; `unpdf.render_page(...)` renders in
  one call.

## 0.27.0 — 2026-10-06

### Added

- Page statistics say how well a page was read, not only what it holds — in `Page`, the
  JSON output and the page stats of the C ABI, .NET (`PageStats`) and Python bindings:
  - `image_coverage` — the share of the page painted by images, 0 to 1: the union of the
    image paints' rectangles, clipped to the page. A full-page scan is near 1, a logo a few
    hundredths, though both are one image paint.
  - `reading_regions` and `column_count` — the text regions the reading order read one after
    another, and the most of them side by side at any height.
  - `ambiguous_layout_regions` — regions read line by line across although a whitespace
    channel divided their text into two sides that each looked like a column of text: the
    rules that split columns declined, and the reading order there is a guess.
  - `rotated_text_runs` — text not set horizontally left to right, which the reading order
    treats as horizontal.
  - `ruled_grids` and `ruled_tables` — ruling-line grids drawn on the page, and tables built
    from them. More grids than tables means a drawn grid produced no table.
  - `rotation` in the page stats of the bindings.
- `parser::xycut::xycut_partition` segments blocks by index and reports the regions it could
  not decide; `Segmentation::column_count` counts the regions side by side.

### Fixed

- On a page that holds a table, the text keeps its reading order: columns are read one after
  the other, and the table is read where it stands — after the text above it in its column,
  before the text below. Every block on such a page used to be sorted by height, which
  interleaved the columns block by block, and two paragraphs that started at the same height
  in different columns were joined into one. Joining blocks on the same row now applies only
  to single lines (the cells of a row), never to paragraphs.
- Two columns of text whose lines sit at different heights are no longer read as a table:
  each row of such a "table" held a single cell. A detected table needs rows with two cells
  or more.
- A page whose `/MediaBox` does not start at the origin had the wrong size — the box's
  upper-right corner was taken for its width and height — and its page-number margins were
  measured from the wrong edge.
- `Page::rotation` is the page's `/Rotate` (inherited from the page tree, normalized to 0,
  90, 180 or 270). It was always 0.
- Inline images (`BI … EI`) count as image paints: in `image_op_count`, in the document's
  scanned-PDF signal, and in deciding whether an image covers the page.
- Whether an image covers the page (which, with an invisible text layer, marks an OCR scan)
  is decided from where the image lands, clipped to the page — not from its size alone.
- A `/Parent` cycle in a damaged page tree no longer recurses without bound while looking up
  an inherited page box.
- Text drawn twice at the same spot on a multi-column page is placed in one reading-order
  region; matching spans back to regions by position could put it in two, or none.

### Removed

- `parser::Column`, the type of a column-detection pass the reading order no longer used.

## 0.26.2 — 2026-10-06

### Fixed

- A line of text written one span per word — common in OCR text layers — is no longer taken
  for a table row. Unruled table detection counted spans as cells, so a run of caption or
  body lines became a table; spans a word space apart now count as one cell, and only a gap
  of half the font size or more separates cells.

## 0.26.1 — 2026-10-06

### Fixed

- A chart is no longer read as a table. Ruled-table detection took the outline of every
  filled shape as a rule, so the bars of a bar chart between its gridlines made a grid and
  the chart's value labels came out as a sparse table. Rules are now what is stroked, or
  filled thin enough to be a rule; the outline of a filled area only completes a ruled
  grid — a shaded row band, a frame painted as a filled ring — and an axis bounded by
  filled areas alone is not a table.
- Cell shading inset a few points from the rules around it no longer adds an empty column
  or row beside each real one.

## 0.26.0 — 2026-10-06

### Fixed

- **Tables in the default Markdown output are tables again.** The standard cleanup preset
  dropped every line without a letter or digit, which took the delimiter row (`| --- |`) out of
  each table — the pipe lines that remained are not a table to any Markdown reader — and also
  dropped rows whose cells are all empty. Soft line breaks no longer leave a trailing space
  before a block or a double space inside a sentence.
- A glyph whose `ToUnicode` entry is a "no mapping" sentinel is decoded through the font's
  `/Encoding` instead of vanishing (`314` read as `3 4`). Glyph names with a variant suffix
  (`one.SP`, `a.smcp`, `uni0041.alt`) resolve to their base character, per the Adobe Glyph List
  specification.
- Two-column pages are read column by column. Reading-order segmentation only split at
  channels five body-font sizes wide, so a typical 12–20 pt gutter never split and the columns
  were read line by line across; a caption or title spanning both columns now splits the page
  into bands instead of blocking the split.
- Stream-mode table detection no longer turns side-by-side text columns or a table of contents
  into a table, finds tables that fill only a small part of a page, and keeps a table whose
  header spans its columns over several lines.
- A numbered section title set in bold at body size (`5. The dynamics`, `3.1. Status`) is a
  heading, its level taken from the number's depth.
- **Filter chains are decoded.** A stream whose `/Filter` is an array — `[/ASCII85Decode
  /FlateDecode]`, which ReportLab writes for every content stream when its ASCII output is on —
  applies each filter to the output of the one before it, each with its own entry of a
  `/DecodeParms` array. Such a page used to come back with no text. `ASCII85Decode`,
  `LZWDecode` (with `EarlyChange`) and `RunLengthDecode` are supported, and the abbreviated
  names inline images use (`A85`, `AHx`, `LZW`, `Fl`, `RL`, `DCT`, `CCF`).
- An image behind a filter chain is extracted: `[/ASCII85Decode /DCTDecode]` yields the JPEG,
  where the ASCII85 text used to be stored as the image. Image samples are re-encoded as PNG
  whichever lossless filters produced them — or none: an unfiltered image was dropped as an
  unsupported format and is now a PNG resource like a `FlateDecode` one.
- A number on a line of its own that ends the line before — the second half of a page range
  (`432: 298-` / `306.`) — is kept as text. It was read as an empty numbered list item and
  dropped. A range broken at its hyphen is rejoined (`298-306`).
- The standard cleanup preset no longer removes line breaks after a number, a Korean
  syllable followed by `.` or `)`, or a hyphen at the end of a line, as though each were a
  list marker standing alone: consecutive references ran together (`866-75.23. Koorstra`)
  and Korean sentences lost the space between them (`…합니다.다음`). Only a marker that is the
  whole line is joined to the line below.
- A superscript or subscript in a table cell is read with the value it marks, after it
  (`0.31*`, not `* 0.31`), in ruled and unruled tables alike.
- **Python:** a document with no extractable text converts to an empty string instead of
  raising `UnpdfError` with kind 0 ("Unknown error") — an image-only page, for instance.
  The string results were declared as `c_char_p`, so an empty result looked like the null
  that signals failure, and no returned string was ever given back to `unpdf_free_string`:
  every conversion leaked its output. Strings are now copied and then freed, as the .NET
  binding already did.
- **.NET:** the binding works in apps that disable reflection-based `System.Text.Json`
  serialization — trimmed and Native AOT apps, and file-based apps (`dotnet run app.cs`).
  `ParseFile`/`ParseBytes` with `ParseOptions`, `GetExtractionQuality`, `GetPageStats` and
  `GetResourceIds` threw `InvalidOperationException` there. The binding now uses
  source-generated serialization and is marked `IsAotCompatible`, so the trim and AOT
  analyzers keep it that way.
- Document metadata (title, author, subject, keywords, …), outline titles and form field
  names and values written in a legacy CJK code page without a byte-order mark — CP949,
  GB 2312/GBK, Big5, Shift_JIS, EUC-JP, as Korean and Japanese tools commonly write the
  title — are decoded in that code page instead of coming back as Latin mojibake
  (`2024³â 3¿ù …` for `2024년 3월 …`). A character the producer damaged decodes as U+FFFD
  rather than as a plausible wrong one. Very short strings (a two-character title) can
  carry too little evidence to tell, and keep the single-byte reading.
- Text strings without a byte-order mark that are not UTF-8 are decoded as PDFDocEncoding,
  as the PDF specification defines them, instead of as Latin-1. The two differ in
  `0x18`–`0x1F` and `0x80`–`0xA0`, where PDFDocEncoding has the bullet, dashes,
  typographic quotes, `™` and `€`; those used to come back as control characters and
  were then dropped. Form field strings took a third path that turned every such byte
  into U+FFFD.
- A text string marked as UTF-8 (`EF BB BF`, PDF 2.0) is decoded as UTF-8.

### Changed

- **Breaking:** `parser::xycut::xycut_segment` takes an `XyCutConfig` instead of two gap
  arguments; `min_gutter` sets the narrower column-gutter cut (equal to `min_x_gap` disables it).

## 0.25.0 — 2026-10-03

### Changed

- **Breaking — one id per resource, the one the rendered output references.** Resource ids
  (`GetResourceIds` / `get_resource_ids` / `unpdf_get_resource_ids`, and the lookups that take
  them) are now the ids Markdown image references use, extension included: `page1_Im0.jpg`
  instead of `page1_Im0`. Before, the inventory and the rendered output named the same image
  differently, so joining an image reference to its metadata meant stripping the extension by
  hand. Ids are listed in reading order (page by page) instead of in no particular order.
- **Breaking — `Document::resources` is a method, not a field.** Each page holds the resources
  collected from it (`Page::images`); `Document::resources()` lists them across the document,
  `resource_count()` counts them and `get_resource(id)` looks one up. The JSON output no longer
  has a top-level `resources` object — the same entries are under each page's `images`.
  `Document::add_resource` is removed.

### Fixed

- Each image was decoded and converted twice when resources were extracted — once for the
  page and once for the document inventory. It is now done once: a 13-page report with
  22 megapixels of CMYK images parses in about 3.3 s instead of 6.5 s.
- Shared images collapse by reading order everywhere. The document inventory used to be
  deduplicated separately, in lexicographic id order, so the copy it kept could be a later
  page's (`page10_…` sorts before `page2_…`) while the rendered output pointed at the first.

## 0.24.0 — 2026-10-03

### Changed

- **Breaking — resource names resolve per resource scope.** `PdfBackend::page_fonts`,
  `decode_text` and `glyph_advances` take a `ResourceScope` (the page, plus the Form XObject
  being interpreted, if any) instead of a `PageId`; a `PageId` converts with `.into()` or
  `ResourceScope::page`. `ContentOp` gains a `form` field (build one with `ContentOp::new`),
  and `LayoutAnalyzer::page_op_counts` returns a `PageOpCounts` struct instead of a tuple.
  Inside a form the same name can mean a different font than on the page, so a page id
  alone cannot say which font a run uses.
- `image_op_count` (on `Page`, and in the page statistics of every binding) now counts image
  paints only, including images painted inside forms. It used to count every `Do`, so a page
  that paints its content through forms looked like an image-only page.

### Added

- `form_op_count` on `Page` and in the page statistics (C ABI `unpdf_page_stats`, C#
  `PageStats.FormOpCount`, Python `get_page_stats`): how many Form XObjects the page paints.
- `Resource::page` and a `page` field in resource info (`unpdf_get_resource_info`,
  `GetResourceInfo`, `get_resource_info`): the page the resource was collected from, 1-based
  like the page markers. Read the page from this field rather than from the resource id,
  whose format is not part of the contract.
- `PdfBackend::xobject`, which says what a `Do` paints in a given scope.

### Fixed

- **Content drawn through Form XObjects is extracted.** A page that paints its text inside a
  form (`q /Fm1 Do Q`) read as empty, and since every `Do` counted as an image the document
  was reported as a scan (`is_scan_pdf`). Forms are now interpreted where they are painted —
  their `/Matrix` composed onto the CTM, their names resolved in their own `/Resources`
  (falling back to the page's), nested forms followed, a form that paints itself drawn once.
  The same applies to everything else that reads the page's operators: table ruling lines,
  the page-covering-image signal and the scan heuristic. A form whose content stream cannot
  be decoded counts towards `undecodable_content_streams`, so strict parsing fails the page.
- Images inside Form XObjects are extracted as resources (a scanner often wraps the page image
  in a form). Their ids name the form they were found in: `page1_Fm1_Im1`.
- `/FlateDecode` images in `DeviceCMYK` and `Indexed` color spaces are extracted as PNG
  instead of being dropped as unsupported: CMYK converts to RGB, palette images are looked up
  in their palette (over a gray, RGB or CMYK base), and samples of 1, 2, 4 and 16 bits are
  read as well as 8. `/Decode` is honoured, so CMYK stored inverted comes out right. `Lab`,
  `Separation` and `DeviceN` images are still dropped and counted in
  `unsupported_image_count`. `RawXObject` gains `color` and `decode`.
- A page without `/Resources` of its own now lists the images of the resources it inherits
  from the page tree, as its fonts already did.
- The NuGet package, the PyPI package and the `unpdf-cli` crate now carry the license text
  (`LICENSE`) next to the `MIT` license expression. Only the npm package had it.

## 0.23.0 — 2026-10-02

### Added

- `StreamingRenderer::render_block_after(previous, block)` — renders a block as it appears
  after `previous` on the same page, including the blank line that separates a list from
  what follows it. A consumer driving its own page loop no longer has to reimplement that
  rule; the batch renderer, the streaming iterator and the CLI now share one definition of
  it instead of three.

### Fixed

- Text in one of the 14 standard fonts named without a `/Widths` array (allowed before
  PDF 1.5) is now measured by the font's own metrics instead of a per-character guess.
  A producer that draws such text one glyph at a time no longer gets words split after
  wide glyphs (`m echanism s`). The widths come from the Adobe Core14 AFM files; the
  common alternate names `Arial`, `TimesNewRoman` and `CourierNew` map to their
  standard equivalents. Other fonts without `/Widths` are still estimated.
- Text in a standard font with no `/Encoding` and no `/ToUnicode` now decodes through
  the font's built-in encoding instead of as Latin-1. Symbol text comes out as the
  Greek letters and math signs it draws (`α ≤ 120°`, where `a £ 120°` came out
  before), ZapfDingbats as dingbats (`✔`, not `4`), and the Latin faces through
  StandardEncoding (code 0x27 is `’`). A run full of control codes is still
  recognised as mis-decoded and suppressed.

## 0.22.0 — 2026-09-28

### Changed

- **Breaking — the CLI's default output directory now carries the input's extension and
  sits next to the input:** `document.pdf` converts into `document_pdf_output/` instead of `document_output/`.
  With the stem alone, two inputs differing only in extension (`report.pdf` beside a `report.docx` converted by a sibling tool) shared one
  directory and the second conversion silently overwrote the first one's `extract.md`
  and images. The extension is lowercased, since `report.PDF` and `report.pdf` are
  the same file where case is ignored. Pass `-o` to choose the directory explicitly, as
  before. The directory also moves from the current working directory to beside the
  input, matching the other two extractors in this family.

### Fixed

Pages whose content stream nests coordinate transforms, and pages with figures beside
the text, lost text outright. Browser-printed PDFs hit both on nearly every page.

- **Nested `cm` transforms were concatenated in the wrong order.** The new matrix must be
  applied before the current one (`cm × CTM`); the reverse agrees only while the CTM is
  the identity or a pure scale. A page that opens with a flipped, scaled CTM and then
  translates into a tall canvas placed every run far off the page, and a run holding only
  a number was then removed as a margin page number — table volumes, citation numbers and
  the digits inside headings (`C3`) went missing. Text and ruling lines share the one
  corrected transform.
- **Unrelated ruling lines were merged into one page-wide table.** Lattice detection
  treated every horizontal and vertical line on a page as a single grid, so a figure frame
  and a separator rule far below it spanned all the text between them, and every run
  whose left edge fell inside that span became a table cell. Headings lost their first or
  last words (`# oncept`) and lines beside figures were cut and reassembled as spurious
  tables. Grids are now inferred per cluster of lines that touch, and a border drawn twice
  a couple of points apart (a background box and its inset frame) snaps to one line at a
  3 pt tolerance instead of producing a sliver column.
- **Words drawn one glyph at a time were split after wide letters.** Glyph advance widths
  were never read, so where one glyph ended was a per-character guess; after a wide glyph
  (`m`, `W`) the guess fell short and the gap read as a word break —
  `Carbon concentrating m echanism s`, `W arburg`, table cells spelled out as `S t a g e`.
  The font's declared widths are now used (`/Widths` and `/MissingWidth` for simple
  fonts, `/W` and `/DW` for Identity-H composite fonts, `/FontMatrix` for Type 3), and
  the text state follows the specification: showing text advances the text matrix,
  line moves are relative to the start of the line, and `Tc`, `Tw`, `Tz`, `TL`, `TD`,
  `'` and `"` take effect and are saved and restored with the graphics state. Runs whose
  widths are measured are joined when they abut instead of by estimate. Fonts without
  declared widths keep the previous estimate. `T*` without a `TL` now moves by the
  specified default leading of 0 rather than an assumed 12.
- **A right-aligned run was glued to the text before it.** A TJ that opens with a large
  offset — how TeX sets `\hfill`, and how many producers place a right-aligned date or a
  tab stop — draws its first glyph far from the text origin, but the run was placed at the
  origin, right where the previous run ended: `**University of Somewhere***October 2022*`.
  Offsets before a TJ's first string now move where the run starts. They depend only on
  the font size, so this holds for fonts without declared widths too.
- **Subscripts and superscripts were split off their lines.** A script set smaller and
  shifted off the baseline by more than the same-line tolerance became a line — then a
  paragraph — of its own, and a superscript was emitted before the line it belongs to:
  `precursor to C` / `4` / `[35]` / `and a useful…`. A smaller line whose runs sit
  beside a neighbouring line's text, within a script's rise or drop of its baseline, is
  now folded into that line. A smaller line that runs across its neighbour's text (a
  byline under a title) stays its own.
- **Prose beside figures was detected as a table, and table cells were spelled out.**
  Table detection looked at runs exactly as the content stream drew them, so a column
  edge could fall at the start of a fragment in the middle of a word
  (`captures ener | gy from`), and a cell assembled from one-glyph runs read `S t a g e`.
  Both detectors now see coalesced runs, the same ones line grouping uses. Text-aligned
  (stream) detection also requires a column edge to be a channel of whitespace: an edge
  that runs of text cross on more than one row in ten is not a column, so justified prose
  whose word boundaries line up by chance is no longer split into cells.

### Added

- `PdfBackend::glyph_advances` — a backend can report each code's advance as the font
  declares it. Defaults to `None`, so existing backends keep compiling and keep the
  estimated extent.

## 0.21.0 — 2026-09-22

### Fixed

Real-world single-column documents were extracted as one glued run with their section
structure lost. Six separate causes, each of which alone produced visible damage:

- **Word spaces were dropped.** TJ kerning adjustments below a font's nominal space width
  were ignored, concatenating words — `Some Road, Somewhere` came out as
  `SomeRoad,Somewhere`. The Latin threshold drops from 200 to 120 thousandths of text
  space: measured word gaps sit at 167-200, while intra-word kerning and display-header
  letterspacing stay at or below 95. The Hangul (500) and CJK (never) rules are unchanged.
- **Reading order broke on right-aligned content.** `TextSpan.width` was always zero, so
  XY-Cut treated every span as a zero-width point and split single-column pages on any
  horizontal gap — a right-aligned date was pushed to the end of the page, away from the
  row it belongs to. Span width is now estimated per script from the font size.
- **Mixed line heights produced phantom headings.** Line grouping scaled its Y tolerance
  by the incoming span's font size, so a large-font line could absorb a small-font
  neighbour a few points away and the two averaged into a mid-size pseudo-heading.
  Tolerance now scales with the smaller of the two sizes.
- **Bold ALL-CAPS section headers were never promoted.** Classification looked only at
  font size, so a header set at body size stayed body text. A style-based rule promotes a
  short bold all-capitals line; mixed-case bold lines are deliberately excluded so job
  titles and names-in-bold stay body text.
- **Hard hyphens were deleted.** De-hyphenation joined any hyphen followed by a lowercase
  letter, so `Self-teaching` became `Selfteaching`. It now requires whitespace after the
  hyphen, which only line-break hyphenation has.
- **Inline emphasis was discarded.** Per-span bold/italic was flattened to plain text.
  The parser now emits styled runs and preserves them through same-row merges.

Markdown assembly, found while fixing the above:

- Emphasis markers wrapped surrounding whitespace (`**word **`), which abuts an adjacent
  emphasis run as `***` and is read as one bold-italic opener. Whitespace is kept outside
  the markers.
- A list was not separated from the paragraph or heading that follows it, and a
  sentence-ending newline before a list marker was doubled, turning every tight list
  loose.

### Changed

- `apply_text_style` moves to the shared `render::syntax` module. The batch and streaming
  renderers had a copy each; they can no longer drift on the rule.

### Known limitations

- The span width is a per-script average advance, not a glyph metric, so a wide estimate
  can still swallow the gap between two columns of one row. Where that happens to a bold
  cell beside an italic one, the markers abut as `***`.
- Label/value row layouts are not reconstructed as tables or definition lists.
- Styled runs fall back to plain text for blocks containing right-to-left text: BiDi
  reordering operates on the joined string and cannot be represented as independent runs.

### Internal

- Five tests were reported green without running: three CLI tests returned early on a
  fixture that has never been committed, and both streaming-equivalence tests looped over
  an empty corpus. All five now build their input in the test, and assert the parsed page
  count and non-empty text so an empty result cannot satisfy them either.

## 0.20.0 — 2026-09-22

### Changed

- **`ExtractMode` is replaced by `ParseOptions::extract_text: bool`** (builder `with_text`),
  and the enum is gone from every surface: the crate root re-export, the streaming options,
  the C ABI (`"extract_mode": "full" | "structure_only"` becomes `"extract_text": <bool>`),
  the .NET binding (`ExtractMode` enum and `ParseOptions.ExtractMode` become
  `ParseOptions.ExtractText`), and the Python options table. With `TextOnly` removed the
  enum had two variants, one of which meant "not the other" — that is a boolean, and naming
  it one makes it symmetric with the `extract_resources` flag beside it.
- **Structure-only no longer suppresses resource extraction.** `extract_text` and
  `extract_resources` are independent axes now; previously `StructureOnly` turned resources
  off as a side effect, so "structure, but keep the images" could not be expressed. Callers
  who relied on that coupling set `extract_resources` to `false` explicitly — which is what
  the default already is.
- `tests/structure_only.rs` pins the contract the parser already followed and nothing
  asserted: **the page survives with its number and dimensions, and its content blocks are
  not built.** No test anywhere exercised the mode before, which is how the sibling variant
  stayed dead through several releases.

- The built-in backend's `page_content` now fails when none of a page's content streams can
  be decoded. A page whose content array failed entirely used to return empty content, while
  a page with a single failed stream already failed — both now behave the same.

### Removed

- **`ExtractMode::TextOnly`**, and with it `ParseOptions::text_only()`, the `Unpdf::text_only()`
  builder, the WebAssembly `ParseOptions.textOnly()`, the C ABI's `"text_only"` value for
  `extract_mode`, and `Unpdf.ExtractMode.TextOnly` in the .NET binding. **No code ever
  compared against the variant** — a document parsed with it was byte-for-byte a document
  parsed with `Full`, on every surface that advertised it. Selecting text without resources
  is `extract_resources` (`ParseOptions::with_resources(false)`, `"extract_resources": false`
  over the C ABI), which is a separate axis and always was. `Full` and `StructureOnly` keep
  their meanings, and `StructureOnly` remains the only variant that gates anything.

  Passing `"text_only"` in the C ABI's options JSON is now rejected rather than silently
  treated as `Full`. The .NET `ExtractMode` enum loses a member, so `StructureOnly`'s
  ordinal shifts; the value crosses the boundary as a string, so only code depending on the
  numeric value is affected.

### Fixed

- `--image-dir` is reflected in the rendered image links. The images were written to the
  directory given, while the markdown kept pointing at `images/`, so choosing a directory
  produced a document whose every image link resolved to nothing. The prefix is now
  derived from the directory actually used -- relative to the output directory when it
  sits inside it, and as given when it does not.

- `ErrorMode::Strict` now fails a page whose content is split across several streams when
  one of those streams cannot be decoded. The undecodable stream was left out and the rest
  of the page reported as complete — while a page whose only content stream could not be
  decoded already failed under strict. Lenient parsing (the default) still keeps what the
  other streams hold.
- `ErrorMode::Strict` no longer fails a page that has no `/Contents` entry. The entry is
  optional — such a page (form fields or annotations only, for instance) is empty, not
  damaged — but it was reported as a parse error, and lenient parsing logged it as a
  failed page.

- A password given to `ParseOptions::with_password` (or `ConvertOptions::with_password`, or the
  C ABI's `password` field) is now offered to the document. It was carried through every
  options struct and stopped one call short of decryption, which only ever tried the empty
  password, so an encrypted document reported `Encrypted` whether or not the caller supplied a
  password and no caller could tell that theirs was ignored. A wrong password is now reported as
  `ErrorKind::InvalidPassword` (7), a discriminant published on every binding surface that
  nothing had ever produced; `Encrypted` (6) keeps its meaning of "no password was offered".
  The empty password is still tried first, so every document that opened before opens unchanged.

### Security

- The lockfile moves `rustls` to 0.23.45 (RUSTSEC-2026-0285: TLS 1.3 handshake messages accepted
  across encryption level boundaries, medium). It reaches this crate through `ureq` behind the
  `ai` feature, so the released CLI binaries and any build with that feature carried it; a
  library consumer resolving their own dependencies was never bound by this lockfile.

### Documentation

- The README states the default error mode and what a lenient default costs. Parsing has
  always been lenient by default, and a successful call can therefore return less than the
  document held; that was only discoverable from the source. The section also points at the
  `extraction_quality` fields that count each kind of loss, and notes that the sibling
  parsers default differently.

### Added

- `ErrorMode` and `ExtractMode` are re-exported at the crate root, alongside the
  `ParseOptions` they configure. Naming the enum required reaching into `unpdf::parser`
  while the struct it fills was already at the root.

- `PdfBackend::page_content_with_losses`, returning the page's content together with the
  number of content streams that could not be decoded (`PageContent`). It has a default
  implementation, so existing backends are unaffected.
- `ExtractionQuality::undecodable_content_streams` and `Page::undecodable_content_streams`:
  page content streams that could not be decoded. Lenient parsing (the default) leaves such
  a stream out and keeps the rest of the page — a page whose only content stream failed came
  back empty — and nothing in the output said so. The count reaches the C ABI
  (`unpdf_get_extraction_quality`, `unpdf_page_stats`), C# (`ExtractionQuality` /
  `PageStats.UndecodableContentStreams`), Python, `warning_message()` and `unpdf info`.

## 0.19.0 — 2026-09-11

### Changed

- **Breaking:** the shared plumbing — error-kind numbering, the C-ABI helpers, (feature `refine`)
  the markdown shape-refinement pass and (feature `ai`) the VLM capabilities — now comes from one
  crate, `unparser-shared`, instead of three (`uncore`, `unrefine` and `unparser-shared`
  together). `refine` and `RefineOptions` are still re-exported from this crate at the same
  paths, so code that names them through `unpdf` is unaffected. Code that named
  `unrefine::RefineOptions` directly has to switch, because `RenderOptions::refine` now holds
  `unparser_shared::refine::RefineOptions`. The refine pass itself now runs on `pulldown-cmark`
  0.13 / `pulldown-cmark-to-cmark` 22 rather than 0.12 / 18. Error kinds, the C ABI and the
  bindings are unchanged.

- The declared minimum supported Rust version is now 1.89. It had said 1.87, which the crate
  has not actually built on for some time — a dependency in the tree raised its own floor —
  so anyone taking the manifest at its word got a compile error rather than a clear refusal.
  1.89 is what `aes` 0.9 requires, and the manifest now says so. CI builds the workspace on
  exactly the declared version, so the two cannot drift apart again.
  The CLI crate, published alongside the library, now declares it as well — it named no
  minimum at all, which reads as "any version" to anyone checking.

- Updated `aes` (0.8 -> 0.9) and `cbc` (0.1 -> 0.2), moving the AES-128-CBC path onto
  `cipher` 0.5. The `rc4` path was already there, so the two halves of the decryption
  code now share one generation of the trait surface rather than pulling in both.

- Refreshed the declared minimum for `colored` (2 -> 3), `indicatif` (0.17 -> 0.18),
  `criterion` (0.5 -> 0.8), `png` (0.17 -> 0.18) and `md-5` (0.10 -> 0.11). The `indicatif`
  bump is the one that matters: 0.17 pulled in `number_prefix`, which is unmaintained
  (RUSTSEC-2025-0119), and 0.18 does not depend on it. `criterion` 0.8 deprecates its
  `black_box` re-export in favour of `std::hint::black_box`, and `png` 0.18 requires a
  seekable reader and returns the output buffer size as an `Option` -- both are test- and
  benchmark-only call sites here.

- Updated `self_update` to 1.3, whose default TLS backend is rustls rather than native-tls.
  Two things fall out of that, and both shrink the CLI's dependency surface:
  - The CLI no longer depends on `reqwest`. Its only use was setting one `Accept` header on
    the release-asset download, which 1.x no longer supports; the download now goes to the
    public release URL directly, which needs no header.
  - The vendored OpenSSL build for musl targets is gone. It existed solely for the
    `self_update` -> `reqwest` -> `native-tls` -> `openssl-sys` chain, and that chain no
    longer exists.
  `TempDir` and `self_replace` are no longer re-exported by `self_update`, so they are now
  direct dependencies, as its own documentation directs. The 0.41 tree also carried an
  optional `quick-xml` 0.23 with two open advisories against it; it was never compiled, but
  it was in the lockfile and had to be exempted from the audit. It is gone, and so is the
  exemption -- `cargo audit` is now clean with nothing ignored.


### Fixed

- An encryption revision this build does not implement (AES-256, that is AESV3 revisions 5
  and 6) is now reported as `UnsupportedVersion` rather than the catch-all kind. It was
  already refused rather than mis-decrypted, but arriving as `Other` made "this build does
  not do that" indistinguishable from any other failure. No discriminant was added: the one
  used has been public on all three binding surfaces from the start.

- Identical images are now one resource instead of one per page that draws them. A document
  that shares a single image XObject across its pages — a running-header logo is the ordinary
  case — was extracted as one resource entry, one copy in the page inventory and one output
  file *per page*, because resources are keyed by page. A 40-page document with one logo
  produced 40 of everything. Image references now point at the first occurrence in reading
  order, which is stable across runs; images whose bytes differ are untouched.

- With AI extraction on, an image that appears more than once is now sent to the vision model
  once, not once per occurrence. The running-header logo above still cost one model call per
  page even after it became one resource. Each of those calls also carried that page's
  surrounding paragraphs as context, so the logo's caption differed from page to page for no
  reason tied to the logo. A repeated image is now captioned once, without any single page's
  context, and every occurrence receives that caption. An image that appears only once is
  still captioned with its surrounding text, as before. If that one call fails, it counts as
  one fallback in `ai_fallback_count`, which counts calls, not occurrences.

- A document whose encryption key is shorter than the cipher accepts is now reported as
  undecryptable instead of aborting the process. Object keys are truncated to
  `min(file key length + 5, 16)` bytes, so a file key under 11 bytes yields a key AES-128
  cannot take, and the previous conversion panicked on that rather than returning.

### Added

- Known-answer tests for the AES-128-CBC path, covering the NIST SP 800-38A vector, a
  PKCS7-padded payload, a payload that is not a whole number of blocks, an IV with no
  ciphertext after it, and the short-key case above. The path had no direct coverage
  before, so a green suite said nothing about whether it still decrypted correctly.

## 0.18.0 — 2026-09-06

### Added

- **AI-assisted extraction (`ai` feature, on by default, inert until configured).**
  Pointing the library or CLI at an OpenAI-compatible endpoint lets a vision model
  describe images the text layer cannot represent — a full-page scan with no
  extractable text, a chart, a photo — and recover tables with their merged-cell
  structure intact, which Markdown table syntax cannot express. Without an endpoint
  configured, output is byte-identical to a build without the feature.
  - `ParseOptions::with_ai` runs the pass over the assembled document; the streaming
    API (`for_each_page`) deliberately does not, since it never materialises one.
  - `RenderOptions::with_ai_refine` adds an optional AI pass over rendered markdown,
    after the existing rule-based `refine`.
  - A failed call never fails extraction: the original content is kept and the
    fallback is counted in `ExtractionQuality::ai_fallback_count`, carried through the
    JSON and FFI surfaces and exposed to both bindings — `AiFallbackCount` on the .NET
    `ExtractionQuality` record, and the `ai_fallback_count` key Python already returns.
  - CLI: `--ai-base-url`, `--ai-api-key` (also `UNPDF_AI_API_KEY`), `--ai-model` and
    `--ai-image-scope` on `convert`, `markdown`, `text` and `json`, plus `--ai-refine`
    on the two that render markdown (`convert`, `markdown`). Supplying only some of
    the three required flags is an error rather than a silent fallback.
  - `convert` normally streams pages; configuring AI switches it to a buffered parse,
    because the passes need an assembled document. The outputs are unchanged — same
    files, same bytes — and a run without AI flags still streams exactly as before.
  - `AiConfig`, `ImageScope` and `AiRefineOptions` are re-exported from the crate
    root, so callers do not need a direct dependency on the shared crate to name the
    types the public API takes.
  - C ABI: `unpdf_parse_*_with_options` accept `ai_base_url`, `ai_api_key`, `ai_model`
    and `ai_image_scope`. A partial set is rejected with `UNPDF_ERROR_INVALID_ARGUMENT`
    rather than silently ignored, matching the CLI.
- **`unpdf_to_markdown_with_options`** — a JSON render-options entry point for the C ABI,
  mirroring the existing `unpdf_parse_*_with_options` convention. The flag bitmask reaches
  four settings and cannot carry the AI refine pass's credentials; this reaches
  `table_fallback`, `max_heading_level`, `cleanup_preset`, `page_selection`,
  `image_path_prefix`, `preserve_line_breaks`, `line_width` and `ai_refine` as well, none
  of which any C-ABI-based binding could previously set. `unpdf_to_markdown` is unchanged.

### Changed

- The `ai` and `refine` features are now listed in the README's feature table, and
  `--refine` is documented in the CLI's Markdown options — both were implemented but
  undocumented.

### Fixed

- The WebAssembly usage examples no longer open with `import init` and `await init()`. The npm
  package is built for bundlers, where the module initialises itself and no `init` export exists,
  so anyone following the first example stopped on its first line. The examples now import the
  functions directly, and the README states the bundler target once up front.

## 0.17.0 — 2026-08-30

### Added

- **Lattice-mode table detection** — tables with explicit ruling lines (drawn
  cell borders, not just aligned text) are now detected directly from the
  page's own vector graphics, complementing the existing text-alignment-based
  detection. This catches bordered tables the alignment heuristic previously
  missed or misclassified as plain paragraphs — sparse cells, short cell
  content, or otherwise low text-occupancy regions that nonetheless have a
  visible grid on the page. When a page has both a ruling-line grid and
  aligned-text evidence, the ruling-line grid takes priority for that region;
  the rest of the page is still processed by the existing detector unchanged.
  No new option is introduced — this runs automatically, the same as the
  existing table detection it complements.
- **List detection** — bulleted and numbered lines are now recognized as list
  items and rendered as real Markdown list syntax (`- item`, `1. item`)
  instead of plain paragraph text. Previously documented but unimplemented:
  the block type existed but was never produced by the parser, so every
  bullet or numbered line fell through to an ordinary paragraph. An ordered
  marker's number is read as printed on the page, not inferred or
  renumbered. Nesting is not detected — every item lands at the top level.

### Fixed

- **Table-of-contents dot leaders (`Chapter 1 .......... 6`) are now normalized
  structurally during layout analysis**, not only by the opt-in cleanup pass. The
  dot run is detected from the original text-fragment positions on the page before
  line-joining collapses their boundaries — a stronger, position-based signal than
  matching the dot count in already-joined text — and a trailing page number is
  folded into `(p.N)` in the same step. This closes a gap where the plain-text
  output (and any consumer that doesn't opt into the markdown cleanup pipeline) saw
  raw dot leaders untouched, and removes a source of duplicated page-number
  fragments the text-level regex pass could produce when leader runs were split
  across multiple fragments. The existing opt-in cleanup pass is unchanged and
  still applies when a table-of-contents line is extracted as a single merged
  fragment rather than separate title/leader/number fragments. The same
  normalization also now applies to a table-of-contents line that a page's
  table detector mistakes for a low-confidence table row (its title/leader/
  number fragments look table-row-shaped) and converts to plain text as a
  fallback — that fallback previously bypassed the normalization entirely.
- **A font whose embedded TrueType `cmap` table advertises only a (3,10) or (0,4)
  subtable — the standard pairing for full Unicode repertoire, including
  supplementary-plane characters — is now decoded correctly.** Subtable selection
  previously only recognized (3,1)/(0,3)/(0,x) pairings, so a lone (3,10)/(0,4)
  subtable was skipped entirely and its text fell through to suppression. Worse,
  when a font shipped both a BMP-only (3,1) subtable and a full-repertoire (3,10)
  one — common for fonts that need to cover characters above U+FFFF — the BMP-only
  subtable was always chosen, silently dropping any supplementary-plane character.
  (3,10)/(0,4) now take priority, per the OpenType spec's own recommendation.
- **A malformed embedded TrueType `cmap` format-12 subtable with an inverted
  character range (`endCharCode < startCharCode`) could crash the process** via an
  integer underflow instead of being skipped as invalid. Such a subtable is now
  rejected before the arithmetic that previously panicked.

## 0.15.0 — 2026-08-28

### Added

- **`ParseOptions` reachable from every C-ABI-based binding (C#, Python)** — the C
  ABI's parse entry points previously took no arguments beyond the document source,
  so no `ParseOptions` field (resource extraction, page selection, password,
  extraction mode, and more) was reachable from C# or Python, even though the Rust
  API and CLI already supported all of them. New C ABI functions
  `unpdf_parse_file_with_options` / `unpdf_parse_bytes_with_options` accept a JSON
  options payload; existing `unpdf_parse_file` / `unpdf_parse_bytes` are unchanged.
  C#: `ParseFile`/`ParseBytes` gained an optional `ParseOptions?` parameter. Python:
  every parsing function gained an optional `options: dict` parameter, and
  `get_resource_ids` / `get_resource_info` / `get_resource_data` — previously
  unreachable from Python entirely — are now exposed. `unpdf-wasm`'s `ParseOptions`
  also gained `withResources`/`withMinImageDimension`, closing a parity gap against
  its own `parseWithOptions` entry point.
- **`/FlateDecode` embedded images are re-encoded as PNG instead of being dropped.**
  Only `DCTDecode` (JPEG) and `JPXDecode` (JPEG2000) image XObjects were ever
  materialized into the resource inventory; `/FlateDecode` — the filter most
  Office-export-to-PDF screenshots and diagrams use — was always classified as an
  undecoded raw format and discarded, even with `extract_resources: true`. 8-bit
  `DeviceGray`/`DeviceRGB` images (including `ICCBased` color spaces, resolved by
  their embedded profile's component count) are now reconstructed into a valid PNG
  container. Other color spaces (Indexed, CMYK, ...) are still dropped, but now
  counted in the new `ExtractionQuality.unsupported_image_count` field — surfaced
  through `unpdf_get_extraction_quality`'s JSON and the C#/Python bindings — so a
  caller can tell "no image" from "image present but not extractable".

### Fixed

- **Resource extraction (`ParseOptions.extract_resources`) ignored
  `min_image_dimension` and included undecodable image formats** when parsing
  through the primary `parse()` API (i.e. every consumer of `parse_file`/
  `parse_bytes`, including the CLI's own resource-extraction flag) — a second,
  independently-drifted copy of the resource-collection logic never applied the
  filtering the streaming API already did. Both paths now share one filter.

## 0.14.0 — 2026-08-24

### Added

- **`PageStats.SuppressedTextRuns` (C#) / `suppressed_text_runs` (Python `get_page_stats`)** —
  the per-page count of text runs the font decoder could not read and discarded. The
  C ABI (`unpdf_page_stats`) has reported this alongside `ocr_text_suppressed` since
  0.12.0; the document-level total (`ExtractionQuality.SuppressedTextRuns` /
  `extraction_quality()["suppressed_text_runs"]`) was already exposed, but neither
  binding surfaced the same signal per page — so a consumer discriminating causes
  across pages in a mixed-quality document (e.g. some pages losing text to an
  unresolvable font while others are clean) had no way to attribute the loss to a
  specific page, unlike the identically-shaped `OcrTextSuppressed` signal. The
  document-level total is unchanged and remains the sum of the per-page counts.

## 0.13.0 — 2026-08-20

### Added

- **Markdown shape-refinement pass** (`RenderOptions.refine`, CLI `--refine`, C-ABI
  `UNPDF_FLAG_REFINE`, C# `MarkdownOptions.Refine`, Python `to_markdown(..., flags=
  UNPDF_FLAG_REFINE)`) — a lossless, idempotent post-processing pass
  ([`unrefine`](https://crates.io/crates/unrefine)) that normalizes table shape,
  ordered-list numbering, link/image path separators, frontmatter formatting, and
  assigns a GitHub-compatible slug to every heading. Never deletes visible text. Off
  by default — existing output is unaffected.
- Gated behind a new `refine` cargo feature (on by default). `unpdf-wasm` excludes
  it: `unrefine` needs a fresh `pulldown-cmark`/`pulldown-cmark-to-cmark` that unpdf
  otherwise has no use for — with the feature off, the wasm bundle delta is
  negligible (+54 bytes).

## 0.12.2 — 2026-08-20

### Fixed

- **A link or image destination containing a space is now wrapped in `<...>`** —
  previously a raw space in the destination (e.g. a resource path built from a
  filename with a space in it) produced Markdown that is not valid CommonMark
  outside `<...>` at all, so a downstream consumer read the literal brackets and
  parentheses as text instead of a link. A destination containing a literal `<`
  or `>` is now backslash-escaped rather than percent-encoded, so the escaped
  target still resolves to the original path.

## 0.12.1 — 2026-08-20

### Fixed

- **Batch rendering (`to_markdown()`) now emits a real image link for an image block** —
  previously it emitted only an HTML comment placeholder and never used the image's resource
  id, so a document with images produced no usable image reference through the batch API at
  all. The streaming renderer (and everything built on it) already did this correctly; batch
  now matches.
- **Streaming rendering now honors `table_fallback` for a table with merged cells** —
  previously it always rendered a plain Markdown table regardless of the option, silently
  losing the merge structure that the batch renderer preserved via HTML fallback. Both
  renderers now share one table-rendering implementation, so they cannot diverge again.

## 0.12.0 — 2026-08-06

### Added

- **Extraction quality reports text runs the decoder discarded** —
  `ExtractionQuality::suppressed_text_runs` (C# `SuppressedTextRuns`, Python
  `suppressed_text_runs`, and per page in `unpdf_page_stats`).

  A run is one text string handed to the decoder — a `Tj` operand, or a single element
  of a `TJ` array.

  When a font's character codes cannot be resolved, the run is discarded rather than
  emitted as mojibake. That policy is unchanged — what changes is that the extraction
  no longer reports plain success afterwards. Content the document held and the output
  does not is now counted, so a consumer can tell "the document did not say this" from
  "we could not read it". Any non-zero value means the extraction is incomplete.

  Counted in runs rather than characters: the discarded text was never decoded, so its
  length is unknowable. Treat non-zero as a boolean "incomplete" signal; the magnitude
  only compares documents to each other.

  `unpdf info` reports the count on its own line when non-zero, alongside the page-loss
  line and for the same reason: `--quiet` silences warnings, and a diagnostic command
  must not hide missing content because the caller asked for less noise.

  `warning_message()` reports it ahead of the empty-text warning, whose text lists
  "unsupported font encoding" among several guesses — when runs were suppressed, that
  cause is observed rather than guessed.

- **Page markers reach the C ABI and the language packages** —
  `UNPDF_FLAG_PAGE_MARKERS` (`8`), C# `MarkdownOptions.PageMarkers`, Python
  `unpdf.UNPDF_FLAG_PAGE_MARKERS`. The option has been in the core renderer and the CLI
  since 0.5.0 but was reachable from neither binding, so a caller outside Rust had no way
  to keep track of which page a passage came from — the common need behind chunking a
  long document.

- **Python exports the markdown flags.** `to_markdown` has always taken a `flags`
  argument, but the constants naming its bits lived in a private module, so the only way
  to use it was to hard-code integers or import from `unpdf._native`.
  `UNPDF_FLAG_FRONTMATTER`, `UNPDF_FLAG_ESCAPE_SPECIAL` and `UNPDF_FLAG_PAGE_MARKERS` are
  now importable from `unpdf`.

### Changed

- **Flag bit `4` is retired.** It was published on all four surfaces as a
  paragraph-spacing option — C `UNPDF_FLAG_PARAGRAPH_SPACING`, C#
  `MarkdownOptions.ParagraphSpacing`, Python `UNPDF_FLAG_PARAGRAPH_SPACING` — and
  documented as "add extra spacing between paragraphs", but it never reached the
  renderer: setting it produced exactly the default output. The C# property and the two
  constants are removed; C# code that sets `ParagraphSpacing` stops compiling, and its
  behaviour was already whatever the library does without it.

  The bit value itself is **not reused**. A caller still passing `4` to the C ABI gets the
  default rendering, which is what it always got.

- **`PdfBackend::decode_text` returns `DecodedText`, not `String`** (breaking for code
  implementing the trait; no effect on library users). A decoder that gives up on a run
  reports it via `DecodedText::suppressed` — an empty string could not distinguish
  "discarded this run" from "this run held no text", and that difference is the whole
  of the new diagnostic.

## 0.11.0 — 2026-07-31

### Upgrade notes

Two things to check before upgrading. Neither is a bug fix, and both are easy to miss
in the lists below.

- **Minimum supported Rust version is now 1.87** (was 1.75). This follows the shared
  `uncore` crate the FFI plumbing moved onto.
- **Three public options that never did anything have been removed** — `HeadingConfig` (and
  `RenderOptions::heading_config`), `CleanupOptions::remove_headers_footers` and
  `CleanupOptions::detect_mojibake`. Code that sets them stops compiling; its behaviour was
  already whatever the library does without them. See **Removed** below.
- **Python: the first parameter of every function is now named `source`, not `path`.**
  A positional call is unaffected — `to_markdown("a.pdf")` keeps working. A call that
  passes it by keyword (`to_markdown(path="a.pdf")`) must be renamed. The parameter now
  accepts the PDF's own bytes as well as a path, which is why it is no longer called
  `path`.

### Added
- Structural-integrity reporting on `ExtractionQuality`, so a caller can tell a
  document that says what it says from what survived a damaged file. A PDF whose
  cross-reference table outlives the objects it points at parses *successfully* over
  a short page set — previously indistinguishable from a genuinely shorter document:
  - `pages_incomplete` — the one field to branch on: pages are known to be missing.
  - `declared_page_count` — the page count the document declares (root `Pages`
    `/Count`), or absent when that declaration was unreadable too.
  - `unresolved_page_nodes` — unreadable page-tree *nodes*. Non-zero means
    incomplete; it is not a count of lost pages, because one unusable intermediate
    node drops its whole subtree.
  - `skipped_object_count` — objects the xref table named that could not be loaded.
    A damage indicator only: most (fonts, annotations, metadata) cost no page.
  - Surfaced everywhere the quality struct already reaches: `warning_message()` (and
    so the CLI), the JSON output, FFI `unpdf_get_extraction_quality`, and the C# and
    Python bindings. All fields are additive and default to the intact case.
  - `unpdf info` now marks a short page set on the `Pages` line, so `--quiet` cannot
    hide it.
- WASM: `PdfDocument.extractionQuality()`, matching what the other bindings expose.
- Python: every function now accepts a path *or* the PDF's own bytes. Paths go through
  `os.fspath`, so `pathlib.Path` works; bytes are parsed in memory through the native
  bytes entry point, with no temporary file. The types are unambiguous (`str` is always
  a path, `bytes` always content), and the accepted union is exported as `PdfSource`.
  The first parameter is named `source` rather than `path` — a positional call is
  unaffected; a caller passing it by keyword (`to_markdown(path=...)`) must rename.
  `is_pdf` and `get_page_count` keep reporting an unparsable PDF by return value
  (`False` / `-1`), while a wrong-*typed* argument now raises `TypeError` — a caller
  bug is not an unparsable PDF, and it previously surfaced as an `AttributeError`
  from the internals.

### Fixed
- **Enumerated and bulleted list items were promoted to headings.** Heading detection refused
  to promote a line opening with one of ten bullet glyphs, and enclosed enumerations
  (①, ⒈, ㈀, ❶ …) were not among them — so a document setting its clause lists in a display
  face turned every item into a heading. Documents that number clauses this way tend to do so
  throughout, which put the noise everywhere at once. The exclusion now covers those three
  Unicode ranges, and the glyph list grew from ten to thirty-three: among others `○ ● ■ □ ◆ ★
  → ► ▹ ◁ ◀ ◃ ◂ ㆍ ㅇ ∙ ◼ ◾` and the en/em dashes. A line starting with any of them is now
  read as a list item, so one that was previously emitted as a heading no longer is.
- **The Markdown escaping and Roman-numeral helpers existed twice**, once per rendering path,
  so batch and streaming output could drift apart wherever one copy was changed and the other
  was not. Both paths now use the same implementation. No output change on its own.

- Extracted text carried C0/C1 control characters straight into the output. PDF string
  literals may legally contain control bytes (`\000` is a valid octal escape) and some
  producers leave NUL padding in the text layer, so such a file is not damaged — but
  reporting the byte back as text wrote a raw NUL into Markdown and text output, and at
  the C ABI the string could not be transported at all: the caller lost the whole page,
  or, for document metadata and outline titles, received "absent" with no error at all.
  Text now passes through a single sanitizing step (page content, metadata, outline
  titles, form field names and values) that removes control characters other than
  `\n`, `\r` and `\t`.
  - Removal rather than `U+FFFD` substitution, because `replacement_char_count` means
    *font decoding failed* and feeds `is_good()`; substituting for transport reasons
    would report clean documents as badly decoded.
  - Sanitizing happens on the way out, after any decode-quality judgement: control
    character *density* is how a mis-decoded run (a CID font read as Latin-1) is
    recognised, and cleaning first would erase that evidence and turn "emit nothing"
    into "emit garbage-derived letters". Such runs stay suppressed.
  - The `InvalidOutput` guard at the ABI boundary is kept as a backstop; it should now
    be unreachable, and reaching it again means the invariant was broken upstream.
- Form field names and values were decoded one byte at a time, with no UTF-16 handling
  at all. A PDF text string is either PDFDocEncoded or UTF-16BE (PDF 1.7 §7.9.2.2), and
  AcroForm producers write these as UTF-16BE *with* the byte-order mark — which is not
  valid UTF-8, so lossy decoding turned the mark itself into two `U+FFFD`. On a real
  form the great majority of field strings are written that way, and their names came
  back as `<?><?>topmostSubform[0].<?><?>Page1[0].<?><?>Step1a[0]…`, one pair per path
  segment; the interleaved NULs were removed by the output-hygiene pass, which recovered
  the ASCII by accident and hid the rest. Field strings now take the UTF-16BE reading,
  so the name is the name.
  - The unmarked form is also handled, but only where it cannot be mistaken: every
    even-offset byte zero, which is an all-ASCII string. A looser rule accepts
    `CHAP\0TER` — plain text with one stray NUL, which is what damaged content looks
    like — and rewrites it as `䍈䅐T䕒`.
  - Consequently an unmarked UTF-16BE string mixing ASCII with anything above `U+00FF`
    keeps the single-byte reading, as does one with no character below `U+0100` (those
    carry no NUL at all, and `Café` reads as valid UTF-16BE too). The mark the
    specification already requires resolves both.
  - Document metadata and outline titles already decoded the marked form; they gain the
    unmarked all-ASCII one.
- Page-tree traversal recursed without cycle detection or a depth bound, so a
  damaged or hostile PDF whose `Pages` node reached back to an ancestor could exhaust
  the stack and abort the process. Replaced with an iterative walk over a visited
  set. (`PdfBackend::outline` already required implementations to guard cycles; only
  the page tree was exempt.)
- An unreadable object stream (`ObjStm`) silently discarded every object it carried;
  those objects are now counted, so "one object skipped" and "a chapter missing" are
  no longer reported identically.
- The repository README's C# section documented a `Pdf` static class and `PdfOptions`
  that do not exist — the same defect fixed in the NuGet README in 0.10.0, still
  present here. Rewritten against the real handle-based `UnpdfDocument` API.
- Python: passing a `pathlib.Path` raised a bare `AttributeError` instead of working.
- README: the Python section showed `to_markdown(pdf_bytes)`, which raised (the
  binding was path-only at the time; bytes are now supported), and read the page count
  from a `page_count` key that `get_info` never returns (it is `section_count`).
- README: `convert --keep-ocr-text` was missing from the options table — the flag the
  low-confidence-OCR warning tells the user to reach for.
- `unpdf_get_title`/`unpdf_get_author`: a value containing a NUL byte silently
  returned `null` with no error at all. Now reports `InvalidOutput` at the ABI
  boundary, matching every other string-returning entry point.
- `unpdf_section_count`/`unpdf_resource_count`: did not clear the last-error slot on
  entry, so a stale error `kind` from an earlier failed call could still be read
  after a later, successful call to these two functions.
- **The CLI update notification went to stdout, corrupting piped output.** `md`, `json`
  and `text` emit document data on stdout, so the notification line landed in the middle
  of it — `unpdf json … | jq .` failed to parse. It now goes to stderr, where it still
  appears in an interactive terminal.

### Changed
- Internal: the FFI last-error/panic-guard plumbing now runs on the shared `uncore`
  crate (thread-local slot, panic guard, boundary-reason helpers) instead of a
  hand-rolled implementation duplicated across the `un*` extraction family. Every
  `ErrorKind` discriminant and every exported C symbol's name and signature stay
  exactly as they were; see Fixed above for the two behavior changes this swap
  surfaced. `rust-version` raised to 1.87 to match `uncore`'s MSRV.
- Internal: each C ABI entry point is now assembled from `uncore`'s scaffold macros
  rather than a hand-written preamble repeated at every one of them. No observable
  change — the exported symbol list is byte-identical and every existing test passes
  unmodified.

### Removed
- **`HeadingConfig` and `RenderOptions::heading_config`**, with the two builder methods that
  set them (`with_heading_config`, `with_heading_analysis`). Nothing read any of it: heading
  level is decided during layout analysis, from the absolute point difference against body
  text and the rank of that size among the sizes actually observed on the page. The
  `h1_min_ratio` / `h2_min_ratio` fields describe a ratio-based scheme that was never how
  this library works, and `korean_patterns` promised pattern matching that does not exist
  here at all. Tuning knobs for the real algorithm need a design of their own rather than a
  struct that reads as if it already provides them.
- **`CleanupOptions::remove_headers_footers` and `CleanupOptions::detect_mojibake`.** Neither
  gated anything — the cleanup pass never read either field — so `CleanupPreset::Standard`
  and `Aggressive`, which set them, advertised header/footer removal and mojibake handling
  that never happened. An option is a promise that the pipeline acts on it.
- `docs/superpowers/` — plan and design notes for a feature shipped in 0.5.0, kept in
  the published docs tree with nothing referencing them.

## 0.10.0 — 2026-07-28

### Added
- Structured error classification, so a caller can tell *why* extraction failed
  without matching on message text:
  - `Error::kind()` returning a stable `ErrorKind` — one variant per `Error`
    variant, with explicit discriminants that are part of the public contract.
  - FFI: `unpdf_last_error_kind()`, written in lockstep with `unpdf_last_error()`
    (every call that records a message records a kind; a successful call clears
    both). Values 1..17 mirror `ErrorKind`; 100+ are FFI-boundary reasons — a null
    or non-UTF-8 argument, a caught panic, output holding an interior NUL byte.
    `UnpdfErrorKind` is declared in `bindings/unpdf.h`.
  - C#: `UnpdfException.Kind` (`UnpdfErrorKind` enum).
  - Python: `UnpdfError` with a `kind` attribute and an `ErrorKind` enum. It
    subclasses `RuntimeError`, which is what this package raised before, so existing
    `except RuntimeError` handlers keep working.
  - This completes the diagnostic surface 0.9.0 started: `extraction_quality` and
    `page_stats` explain a *successful* parse that produced no text, while error
    kinds explain a parse that failed at all — previously reachable only by string
    matching.

### Fixed
- C#: error messages were decoded as ANSI while the native side emits UTF-8, so
  messages embedding a non-ASCII file path came back mangled.
- C#: the NuGet package README documented a `Pdf` static class that does not exist —
  every sample in it failed to compile. Rewritten against the real `UnpdfDocument`
  API.
- Python: the README's install command named the import name (`unpdf`) rather than
  the distribution (`unpdf-markdown`).

### Documentation
- README (both the repository and the per-binding ones) now covers failure handling
  and, for Python, the `get_extraction_quality` / `get_page_stats` surface added in
  0.9.0.
- The searchable-scan caveat on `page_stats` (a page image with an invisible OCR
  layer reports `text_op_count > 0`; combine with `ocr_text_suppressed`) now appears
  in the C# and Python API docs as well, not only in `unpdf.h` and the README —
  consumers reading IDE tooltips were being shown the naive two-term rule.

## 0.9.0 — 2026-07-23

### Added
- Introspection surface for telling a scanned (image-only) page apart from a genuinely
  blank page — the "why is my extraction empty?" question consumers could not answer:
  - `Page::text_op_count` / `Page::image_op_count`: per-page counts of text-showing
    operators (`Tj`/`TJ`/`'`/`"`) and XObject `Do` invocations, gathered during the
    existing content-stream traversal at no extra cost. `text_op_count == 0` with
    `image_op_count > 0` identifies an image-only page; both 0 means a blank page.
    Serialized in JSON output (omitted when 0). Works per page, so mixed documents
    (text + scanned pages) are classified page by page — the document-level
    `is_scan_pdf` flag cannot do that.
  - FFI: `unpdf_get_extraction_quality` (JSON of `ExtractionQuality`, including
    `is_scan_pdf` and `suppressed_ocr_pages`) and `unpdf_page_stats` (per-page counts
    plus `ocr_text_suppressed`).
  - C#: `UnpdfDocument.GetExtractionQuality()` / `GetPageStats(int)` with typed
    `ExtractionQuality` / `PageStats` DTOs.
  - Python: `get_extraction_quality(path)` / `get_page_stats(path, page_number)`.

### Documentation
- `unpdf_resource_count` semantics: it counts the extracted-resource inventory, which
  the FFI parse path leaves empty (resource extraction defaults to off since 0.4.0),
  so it returns 0 there — it was never a count of images referenced by content
  streams. C#/Python docs updated accordingly; use the new page stats for scan
  detection instead.

## 0.8.0 — 2026-07-21

### Security
- Bump `crossbeam-epoch` 0.9.18 → 0.9.20 (RUSTSEC-2026-0204: invalid pointer dereference in the
  `fmt::Pointer` impl for `Atomic`/`Shared`). A transitive dependency of `rayon`; lifted within the
  existing semver range, so it is a lockfile-only change.

### Added
- Low-confidence OCR text layers are dropped. A searchable scan carries its OCR result
  as invisible text over the page image; when the OCR recognised nothing readable — a
  drawing, a stamp, a poor scan — the page now yields the image alone instead of a wall
  of meaningless characters. A page qualifies only when a raster image covers it, the
  text is drawn in rendering mode 3, *and* the text has no word structure, so visible
  text is never affected. Reported via `ExtractionQuality::suppressed_ocr_pages`; opt
  out with `ParseOptions::with_ocr_suppression(false)` or `unpdf convert --keep-ocr-text`.
- Predefined CJK CMap support for Type0 fonts without a ToUnicode map: `KSC-EUC`,
  `KSCms-UHC` (Adobe-Korea1), `90ms-RKSJ` (Adobe-Japan1), `GBK-EUC` (Adobe-GB1) and
  `ETen-B5` (Adobe-CNS1), in both writing modes, plus the `UniXX-UCS2`/`UniXX-UTF16`
  CMaps (decoded as UTF-16BE). Code→CID tables are generated at build time from the
  Adobe `cid2code.txt` files already shipped for CID→Unicode lookup. Decoding agrees
  with the vendor codecs (EUC-KR, CP949, CP932, GBK, Big5) on 98.7% of mapped codes;
  the remainder are punctuation where Adobe's character collection and the vendor
  codec legitimately disagree (e.g. `⋯` vs `…`).

### Fixed
- `unpdf convert` computed extraction-quality warnings but never printed them.
- CID→Unicode lookup picked the first code point listed for a CID, which is sometimes
  a compatibility duplicate — Adobe-GB1 CID 3795 resolved to the Kangxi radical `⽂`
  instead of `文`. Radicals, compatibility ideographs, Hangul fillers and U+2329/232A
  are now skipped when the CID has an ordinary code point. Affects every CID-keyed
  font, including the Identity-H path.
- Composite (Type0/CID) fonts with no usable CMap no longer fall back to byte-wise Latin-1 decoding,
  which produced mojibake (`°Ë ,¥õ ²ô`). The guard previously covered only `Identity-H/V`, so Type0
  fonts using a predefined CMap (e.g. `/Encoding /KSC-EUC-H` in scanner OCR layers) leaked garbage
  text. Such fonts now yield no text. Predefined CJK CMap support itself is tracked separately.
- Extracting the same PDF twice produced different output. PDF dictionaries were `HashMap`s, whose
  iteration order is seeded per instance, so a page's XObjects came out shuffled on every run:
  images were appended to the Markdown in a different order, and — because image dedup keeps the
  first occurrence as canonical — the same picture was written under a different filename each
  time. Dictionaries are now `BTreeMap`s, so every dictionary traversal is ordered by key. Verified
  byte-identical across repeated extractions of 38 documents.

## 0.7.1 — 2026-07-05

Also ships the parsing-quality and CI work that accumulated on `main` after the v0.7.0 tag.

### Security
- Bump `tar` 0.4.44 → 0.4.46 (RUSTSEC-2026-0067 symlink-traversal chmod, RUSTSEC-2026-0068 PAX size
  header ignored). Both fixed in ≥ 0.4.45; lifted within the existing semver range.
- Add a `cargo audit` CI gate (Security Audit job) with a documented `.cargo/audit.toml`. The only
  accepted advisories are quick-xml 0.23 RUSTSEC-2026-0194/-0195 — an optional, uncompiled transitive
  of self_update's S3 backend (unused; unpdf has no direct quick-xml dependency).

### Added
- Scanned-PDF detection — recognizes image-only PDFs with no embedded fonts and flags them via
  extraction-quality diagnostics instead of emitting empty output.

### Fixed
- Header/footer filtering was skipped on pages containing tables, leaking page numbers and running
  headers into extracted headings; the filter now runs regardless of table presence.
- Deterministic layout output — `ToUnicodeMap` and TrueType `cmap` tables now use `BTreeMap`, so
  repeated runs over the same document produce byte-identical Markdown (verified via two-run diff).
- Inline table-of-contents dot-leader cleanup threshold raised from 4+ to 8+ dots, avoiding false
  removal of legitimate dotted text.
- CI: npm publish uses `--access public` so `@iyulab/unpdf` publishes correctly.

## 0.7.0 — 2026-05-31

### Added
- **WebAssembly support** — `unpdf-wasm` crate with wasm-bindgen bindings (`PdfDocument`, `ParseOptions`,
  `parse()`, `parseWithOptions()`). Published to npm as `@iyulab/unpdf`.
- CI: `build-wasm` job (bundler + nodejs targets + wasm-pack test)
- CI/CD: `publish-npm` job in release workflow for automatic npm publishing

### Changed
- Node.js runtime upgraded from 20 → 24 in GitHub Actions (EOL: 2026-06-02)

### Fixed
- `ExtractionQuality::warning_message()` returned strings with a "Warning: " prefix, causing the CLI
  to output "Warning: Warning: …" when displaying quality diagnostics. Prefix removed; callers own the label.

## 0.6.4 — 2026-05-31

### Fixed
- CLI: `manual_contains` and `io_other_error` Clippy suggestions applied
- WASM: suppress `dead_code` warnings on wasm-bindgen struct fields

## 0.6.3 — 2026-05-12

### Added
- `RenderOptions::with_minimal_cleanup()`, `with_standard_cleanup()`, `with_aggressive_cleanup()`,
  `without_cleanup()` — convenience builder shortcuts (previously required `with_cleanup_preset(CleanupPreset::…)`)
- CLI `convert` completion now reports written file paths, image count → directory, and total word count

### Changed
- `MultiFormatWriter::finish()` now returns `WriteSummary { md_path, txt_path, json_path, image_count, word_count }`
  instead of `()`. Callers no longer need to call `image_count()` before `finish()`.
- CLI `convert`: word count displayed in completion summary (non-quiet mode)

### Fixed
- Pre-existing Clippy warnings cleaned up: `approx_constant` (tokenizer, backend tests),
  `single_match` (raw_parser_test), `map_or` and `print_literal` (realworld_test example)

## 0.6.2 — 2026-05-12

### Performance
- RwLock font caches — parallel reads on cache hit instead of exclusive Mutex lock;
  ~25% faster on multi-threaded parallel parsing workloads

## 0.6.1 — 2026-05-12

### Performance
- Sample-based image hash — O(1) per image (head+tail 64-byte sample) instead of O(size) full hash

## 0.6.0 — 2026-05-12

### Added
- **Image deduplication** — identical images (same bytes) are written to disk only once;
  duplicate references in Markdown reuse the canonical file path. Reduces output size for
  PDFs that repeat logos, watermarks, or decorative images across pages.

## 0.5.0 — 2026-05-09

### Added

- **Page boundary markers** — opt-in `<!-- page N -->` HTML comment markers at each page
  boundary in Markdown output. Markers are invisible in rendered Markdown but make it
  trivial to correlate extracted text with source PDF page numbers (regex: `<!-- page (\d+) -->`).
  - `PageMarkerStyle` enum (`None` | `Comment`) added to `RenderOptions`
  - `RenderOptions::with_page_markers(PageMarkerStyle::Comment)` builder method
  - CLI: `--page-markers` flag on `markdown` and `convert` subcommands
  - Works in both streaming (`convert`) and non-streaming (`markdown`) render paths
  - Default is `None` — existing output unchanged unless opted in

## 0.4.3 — 2026-04-14

Validation release for the 0.4.2 self-update fix + housekeeping.

### Changed
- CI/CD: `release.yml` gains a `cleanup-old-releases` job that deletes
  GitHub releases (and their git tags) beyond the 10 most recent after
  each successful release. Keeps the releases page and tag list
  bounded; aligns with CLAUDE.md's GitHub Actions storage policy.

## 0.4.2 — 2026-04-14

### Fixed
- `unpdf update` failed with `ZipError: unsupported Zip archive:
  Compression method not supported` when updating from 0.4.0/0.4.1 on
  Windows. Root cause: `self_update` 0.41's `archive-zip` feature alone
  enables **stored-only** (uncompressed) zip support. PowerShell's
  `Compress-Archive` (used by our release workflow) emits Deflate
  (method 8) archives, which requires the separate
  `compression-zip-deflate` feature. Added that feature to
  `cli/Cargo.toml::self_update`. `zip` crate now pulls `flate2` as
  verified in `Cargo.lock`.
- **Affects users on 0.4.0 / 0.4.1**: because the buggy self-update
  lives in the binary being replaced, those versions cannot update
  themselves past this fix. Install 0.4.2 manually (see README) and
  all subsequent `unpdf update` runs will work.

## 0.4.1 — 2026-04-14

Completes the image story left open in 0.4.0.

### Added
- Images are extracted by default again (reverts 0.4.0's opt-in after
  the streaming pipeline made per-page flush-to-disk safe) — parsed
  images now flow page-by-page into `<out>/images/` and are embedded
  as `![](images/<id>)` references in `extract.md`.
- `Block::Image` blocks are now emitted into `page.elements` with the
  resource id matching the on-disk filename, so any downstream renderer
  (including future layout-aware ones) sees images inline.
- `ParseOptions::min_image_dimension` (default `64`) drops tiny
  decorative xobjects (logos, bullets, rule lines, tracking pixels).
  Set to `0` to keep every image.
- `Page.images: Vec<(String, Resource)>` field for per-page image
  enumeration during streaming.
- CLI:
  - `--no-images` opt-out (replaces the 0.4.0 `--images` opt-in)
  - `--min-image-size <PX>` (default 64)
  - Finish banner now reports how many images were written

### Changed
- Non-renderable image formats (raw FlateDecode pixel buffers, unknown
  encodings that would land as `.raw`/`.bin`) are no longer written to
  disk or referenced in MD — they produced broken-icon refs. Will be
  revisited in a follow-up when PNG reconstruction lands.
- CI: new `version-check` job guards against version drift across
  `Cargo.toml`, `cli/Cargo.toml`, `bindings/python/pyproject.toml`,
  `bindings/csharp/Unpdf/Unpdf.csproj`, and `cli` → `unpdf` workspace
  dep.

### Validated
- 2298-page / 165 MB reference PDF: **1062 images** extracted with
  default `--min-image-size 64` (vs 1272 unfiltered), **1062 MD refs**
  matching on-disk files, ~19 s wall-clock, ~1 s TTFB.

## 0.4.0 — 2026-04-14

### BREAKING

- `ParseOptions::extract_resources` default changed `true` → `false`.
  Large PDFs no longer silently load all images into memory. Opt in via
  `.with_resources(true)` or `Unpdf::with_images(true)`.
- CLI `unpdf convert` default output is now Markdown only. Use `--all`
  or `--formats md,txt,json` for multi-format fan-out.
- `ParseOptions::memory_limit_mb` field removed (deprecated and
  non-functional since 0.1.8). Use `with_pages` to limit scope.
- `Unpdf::with_memory_limit_mb` builder method removed (same reason).

### Added

- Streaming parse pipeline: `PdfParser::for_each_page`, `ParseEvent`
  (`DocumentStart` / `PageParsed` / `PageFailed` / `Progress` /
  `DocumentEnd`), `PageStreamOptions`.
- `QualityAccumulator` for incremental quality metrics.
- `StreamingRenderer::render_block_public` adapter for external
  renderers that drive their own page loop.
- CLI flags: `--formats`, `--all`, `--images`, `--image-dir`, `--window`.
- Per-page progress bar shows `N/total` during convert.
- Integration test `tests/streaming_equivalence.rs` — parallel vs
  sequential structural equivalence.
- CLI smoke tests `cli/tests/cli_streaming.rs`.

### Changed

- `PdfParser::parse()` now routes through the streaming pipeline
  internally (signature unchanged, `Document` still fully materialized
  for existing users).
- `PdfBackend` trait now requires `Send + Sync`; backend font caches
  switched from `RefCell` to `Mutex` for thread safety.
- Resource extraction fused into the main parse loop — second full
  page iteration removed.
- Quality metrics computed incrementally; no more multi-MB
  `plain_text()` reassembly at end of parse.

### Performance

- rayon page-parallel parsing with bounded reorder window
  (`ReorderBuffer`) preserves page_num ASC output order.
- 2298-page / 165MB PDF target: time-to-first-byte in seconds, wall-
  clock multi-fold faster on multi-core, peak RSS an order of
  magnitude lower. See `dev-docs/perf-validation.md` and the validation
  record in `dev-docs/perf-history.md` (updated at release).

### Migration

See `MIGRATION-0.4.md`.

## 0.3.0 and earlier

See git history.
