<!-- Generated from benchmark results; edit the generator, not this file. -->

# Benchmarks

Measured on **unpdf 0.70.0** (the published package) on 2027-01-02. Scores come from each benchmark's own evaluator; nothing here is re-implemented.

The benchmarks on this page are also run during development, as regression checks, and no held-out set exists: read the scores as results on public test sets the library has been developed against.

## In short

- opendataloader-bench: overall 0.917, rank 6 of 24 engines; furthest behind on MHS 0.873 (highest ranked: 0.965).
- olmOCR-Bench: 41.0% on the scorer's average; apart from the math and old-scan files, pass rates run from long_tiny_text 46.2% to multi_column 71.2%.
- unpdf reads the PDF's text layer on a CPU.

## opendataloader-bench

[opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench): 200 PDFs with Markdown ground truth (Apache-2.0). NID = reading-order text similarity, TEDS = table structure, MHS = heading structure. Each is averaged over the documents it applies to (last column): TEDS only over documents whose ground truth has a table, MHS only over those with headings. A document's overall score is the mean of the metrics that apply to it, and Overall is that score averaged over all documents -- so it is not the mean of the three rows below it.

| Metric | Score | Documents scored |
|---|---|---|
| Overall | **0.917** | 200 |
| NID | 0.934 | 200 |
| TEDS | 0.899 | 42 |
| MHS | 0.873 | 107 |

### Compared with other engines (rank 6 of 24)

Other engines' scores are the runs the benchmark repository itself publishes, cited as-is with their version and date, except the rows marked "measured here" or "submitted". Several of them run vision models on a GPU; this library reads the PDF text layer on a CPU.

Each engine is ranked once, at the newest version listed; its other rows are shown without a rank.

Against papernaru 1.0.0, the highest-ranked other engine, the mean per-document difference in overall score (this library minus that engine) is -0.057, 95% bootstrap interval -0.077 to -0.041 (200 documents, paired, resampled 10,000 times): the interval excludes zero.

Rows marked "measured here" were converted on a CPU with each engine's Python API, as called here (docling `DocumentConverter().convert(path).document.export_to_markdown()`, liteparse `LiteParse(output_format="markdown", ocr_enabled=False).parse(path).text`, pdf-inspector `pdf_inspector.process_pdf(path).markdown`, pymupdf4llm `pymupdf4llm.to_markdown(path)`, markitdown `MarkItDown().convert(path).text_content`; default options except OCR, which is off, since this page compares reading the text layer; a document that fails to convert is scored as empty output) and scored with the same evaluator and dataset revision as this page. No document failed to convert with liteparse 2.26.0, pdf-inspector 1.27.2, pymupdf4llm 2.3, markitdown 0.1.10. The number of failed documents was not recorded for docling 2.135.0.

Rows marked "submitted" are outputs their authors offered to the benchmark in pull requests it has not merged. Those outputs were scored here with the same evaluator and dataset revision as this page; the engines were not run here, and their settings are the ones their authors chose. They count in the rank. Each has one row, its default configuration; other configurations in the same pull requests are not ranked (overall: lm-kit-ocr 0.963, kordoc-plain 0.949, rayopdf-plain 0.944, pdfluent-fast 0.857).

ms/page is conversion time per page on one machine (AMD Ryzen 5 3500U with Radeon Vega Mobile Gfx (8 threads)): one document at a time in one process, each document's fastest of several conversions, summed over the corpus. It is shown only for this library and the engines measured here on the same machine; every page in this corpus is a one-page document, so it does not show multi-page parallelism. "not timed here" marks an engine measured here whose conversion was not timed on this machine. Taking each document's median conversion instead of its fastest gives 23.1 ms/page for this library.

| Rank | Engine | Version | Overall | NID | TEDS | MHS | ms/page | Measured |
|---|---|---|---|---|---|---|---|---|
| 1 | papernaru | 1.0.0 | 0.974 | 0.978 | 0.963 | 0.965 | -- | 2026-12-31 ([submitted](https://github.com/opendataloader-project/opendataloader-bench/pull/43)) |
| 2 | lm-kit | 2026.9.8 | 0.948 | 0.955 | 0.934 | 0.939 | -- | 2026-09-25 ([submitted](https://github.com/opendataloader-project/opendataloader-bench/pull/34)) |
| 3 | kordoc | 4.15.7 | 0.937 | 0.938 | 0.936 | 0.933 | -- | 2026-09-28 ([submitted](https://github.com/opendataloader-project/opendataloader-bench/pull/35)) |
| 4 | folio | 0.11.7 | 0.924 | 0.947 | 0.894 | 0.879 | -- | 2026-09-22 ([submitted](https://github.com/opendataloader-project/opendataloader-bench/pull/33)) |
| 5 | rayopdf | 0.5.0 | 0.917 | 0.926 | 0.915 | 0.898 | -- | 2026-11-25 ([submitted](https://github.com/opendataloader-project/opendataloader-bench/pull/40)) |
| 6 | **unpdf** | 0.70.0 | 0.917 | 0.934 | 0.899 | 0.873 | 17.4 | 2027-01-02 |
| 7 | pdfluent-auto * | 1.3.0 | 0.915 | 0.936 | 0.869 | 0.868 | -- | 2026-11-02 ([submitted](https://github.com/opendataloader-project/opendataloader-bench/pull/38)) |
| 8 | opendataloader-hybrid | 2.2.1 | 0.907 | 0.934 | 0.928 | 0.821 | -- | 2026-04-06 |
| 9 | pdf4rag | 0.5.1 | 0.907 | 0.929 | 0.916 | 0.846 | -- | 2026-12-25 ([submitted](https://github.com/opendataloader-project/opendataloader-bench/pull/42)) |
| 10 | docling * | 2.135.0 | 0.891 | 0.905 | 0.925 | 0.830 | not timed here | 2026-10-08 (measured here) |
| 11 | docmill | 0.1.0 | 0.887 | 0.919 | 0.779 | 0.832 | -- | 2026-12-23 ([submitted](https://github.com/opendataloader-project/opendataloader-bench/pull/41)) |
| 12 | nutrient | 1.0.1 | 0.885 | 0.925 | 0.708 | 0.819 | -- | 2026-04-30 |
| 13 | liteparse | 2.26.0 | 0.884 | 0.913 | 0.780 | 0.836 | 16.2 | 2026-12-30 (measured here) |
| -- | docling | 2.84.0 | 0.882 | 0.898 | 0.887 | 0.824 | -- | 2026-04-06 |
| 14 | opendataloader-hybrid-hydrogen | 2.2.1 | 0.877 | 0.926 | 0.796 | 0.769 | -- | 2026-04-08 |
| 15 | pdf-inspector | 1.27.2 | 0.870 | 0.911 | 0.800 | 0.777 | 12.9 | 2026-12-30 (measured here) |
| 16 | pymupdf4llm * | 2.3 | 0.863 | 0.902 | 0.773 | 0.779 | 547.0 | 2026-12-30 (measured here) |
| 17 | marker | 1.10.1 | 0.861 | 0.890 | 0.808 | 0.796 | -- | 2026-01-06 |
| 18 | opendataloader-hybrid-helium | 0.2.0-SNAPSHOT | 0.845 | 0.879 | 0.807 | 0.755 | -- | 2026-04-17 |
| 19 | unstructured-hires | 0.17.2 | 0.841 | 0.904 | 0.588 | 0.749 | -- | 2026-04-06 |
| 20 | edgeparse | 0.3.0 | 0.837 | 0.894 | 0.717 | 0.706 | -- | 2026-04-06 |
| 21 | mineru | 2.7.0 | 0.831 | 0.857 | 0.873 | 0.743 | -- | 2026-01-06 |
| 22 | opendataloader | 2.2.1 | 0.831 | 0.902 | 0.489 | 0.739 | -- | 2026-04-06 |
| -- | pymupdf4llm | 0.2.0 | 0.732 | 0.885 | 0.401 | 0.412 | -- | 2025-11-27 |
| 23 | unstructured | 0.17.2 | 0.686 | 0.882 | 0.000 | 0.388 | -- | 2026-04-06 |
| 24 | markitdown | 0.1.10 | 0.589 | 0.844 | 0.273 | 0.000 | 363.3 | 2026-12-30 (measured here) |
| -- | markitdown | 0.1.5 | 0.589 | 0.844 | 0.273 | 0.000 | -- | 2026-04-06 |
| -- | liteparse | 1.2.1 | 0.576 | 0.866 | 0.000 | 0.000 | -- | 2026-04-06 |

\* Runs a learned layout model (docling 2.135 with its default layout model, Heron, and TableFormer for tables; pdfluent 1.3 in its auto mode, with its layout and table models; pymupdf4llm 2.3 with pymupdf_layout, an ONNX model), not the text layer alone.

Engines with the same overall score as this library are listed before it and count ahead of it in the rank.

Reproduce:

```bash
# Python 3.13 or newer (what the evaluator declares)
git clone https://github.com/opendataloader-project/opendataloader-bench && cd opendataloader-bench && git checkout 7af1d8f4d0c09f51ea1a5c6ba5f66e993286d109
pip install unpdf-markdown==0.70.0 apted rapidfuzz beautifulsoup4 lxml
python - <<'EOF'
import pathlib, unpdf
out = pathlib.Path('prediction/unpdf/markdown')
out.mkdir(parents=True, exist_ok=True)
for pdf in sorted(pathlib.Path('pdfs').glob('*.pdf')):
    (out / f'{pdf.stem}.md').write_text(unpdf.to_markdown(str(pdf)), encoding='utf-8')
EOF
python src/evaluator.py --prediction-root prediction --engine unpdf
# scores: prediction/unpdf/evaluation.json, under metrics.score
```

## olmOCR-Bench

[olmOCR-Bench](https://huggingface.co/datasets/allenai/olmOCR-bench) (ODC-BY): 1,403 PDF pages checked by unit tests (text present/absent, reading order, tables). Scored with the official [`olmocr.bench`](https://github.com/allenai/olmocr) scorer.

Average of the 8 per-file scores below, as the official scorer reports it: **41.0%** (the scorer's 95% bootstrap interval: 39.9% to 41.9%). Read it by file: `arxiv_math` and `old_scans_math` require LaTeX math output, and `old_scans` requires OCR of scanned pages -- both outside what a text-layer extractor does. `baseline` is the benchmark's sanity check that each page's output is not blank, not endlessly repeating, and in the expected character sets.

| Test file | Pass rate | Tests |
|---|---|---|
| arxiv_math | 0.6% | 17/2927 |
| headers_footers | 47.4% | 360/760 |
| long_tiny_text | 46.2% | 204/442 |
| multi_column | 71.2% | 629/884 |
| old_scans | 13.3% | 70/526 |
| old_scans_math | 0.0% | 0/458 |
| table_tests | 61.9% | 633/1022 |
| baseline (the benchmark's sanity check) | 87.3% | 1217/1394 |

Dataset revision `54a96a6fb6a2bd3b297e59869491db4d3625b711`, scorer revision `f7cfe4c22098b154c76b6ec950d1c0a464eecf8d`.

### Scores other systems report

Overall scores as their sources publish them, not re-run here. The sources differ in scorer and dataset revisions, so this is not a controlled comparison and no rank is given.

| System | Version | Overall | Reported by | Date |
|---|---|---|---|---|
| Chandra OCR 2 | 0.2.0 | 85.9% | [self-reported in the vendor's release notes; not in the benchmark README](https://github.com/datalab-to/chandra/releases/tag/v0.2.0) | 2026-03-18 |
| Mistral OCR | 4 | 85.2% | [self-reported by the vendor (overall only); not in the benchmark README](https://mistral.ai/news/ocr-4) | 2026-06-23 |
| Chandra OCR | 0.1.0 | 83.1% | [olmOCR-Bench README table; reported by the model authors (marked *)](https://github.com/allenai/olmocr/blob/f7cfe4c22098b154c76b6ec950d1c0a464eecf8d/olmocr/bench/README.md#results) | 2025-11-06 |
| Infinity-Parser 7B | -- | 82.5% | [olmOCR-Bench README table; reported by the model authors (marked *)](https://github.com/allenai/olmocr/blob/f7cfe4c22098b154c76b6ec950d1c0a464eecf8d/olmocr/bench/README.md#results) | 2025-11-06 |
| olmOCR | 0.4.0 | 82.4% | [olmOCR-Bench README table; reproduced by the benchmark authors](https://github.com/allenai/olmocr/blob/f7cfe4c22098b154c76b6ec950d1c0a464eecf8d/olmocr/bench/README.md#results) | 2025-11-06 |
| PaddleOCR-VL | -- | 80.0% | [olmOCR-Bench README table; reported by the model authors (marked *)](https://github.com/allenai/olmocr/blob/f7cfe4c22098b154c76b6ec950d1c0a464eecf8d/olmocr/bench/README.md#results) | 2025-11-06 |
| Marker | 1.10.1 | 76.1% | [olmOCR-Bench README table; reproduced by the benchmark authors](https://github.com/allenai/olmocr/blob/f7cfe4c22098b154c76b6ec950d1c0a464eecf8d/olmocr/bench/README.md#results) | 2025-11-06 |
| DeepSeek-OCR | -- | 75.7% | [olmOCR-Bench README table; reproduced by the benchmark authors](https://github.com/allenai/olmocr/blob/f7cfe4c22098b154c76b6ec950d1c0a464eecf8d/olmocr/bench/README.md#results) | 2025-11-06 |
| MinerU | 2.5.4 | 75.2% | [olmOCR-Bench README table; reported by the model authors (marked *)](https://github.com/allenai/olmocr/blob/f7cfe4c22098b154c76b6ec950d1c0a464eecf8d/olmocr/bench/README.md#results) | 2025-11-06 |
| Mistral OCR API | API (unversioned) | 72.0% | [olmOCR-Bench README table; reproduced by the benchmark authors](https://github.com/allenai/olmocr/blob/f7cfe4c22098b154c76b6ec950d1c0a464eecf8d/olmocr/bench/README.md#results) | 2025-11-06 |
| Nanonets-OCR2-3B | -- | 69.5% | [olmOCR-Bench README table; reproduced by the benchmark authors](https://github.com/allenai/olmocr/blob/f7cfe4c22098b154c76b6ec950d1c0a464eecf8d/olmocr/bench/README.md#results) | 2025-11-06 |

### Reproduce

```bash
# Python 3.11 or newer, on Linux or macOS: the scorer looks outputs up by forward-slash paths,
# so on Windows it finds none and every test fails
git clone https://github.com/allenai/olmocr && git -C olmocr checkout f7cfe4c22098b154c76b6ec950d1c0a464eecf8d
pip install -e "./olmocr[bench]" unpdf-markdown==0.70.0 huggingface_hub
playwright install chromium
python - <<'EOF'
import pathlib, unpdf
from huggingface_hub import snapshot_download
snapshot_download('allenai/olmOCR-bench', repo_type='dataset',
                  revision='54a96a6fb6a2bd3b297e59869491db4d3625b711', local_dir='olmOCR-bench')
data = pathlib.Path('olmOCR-bench/bench_data')
for pdf in sorted((data / 'pdfs').rglob('*.pdf')):
    out = data / 'unpdf' / pdf.parent.name / f'{pdf.stem}_pg1_repeat1.md'
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(unpdf.to_markdown(str(pdf)), encoding='utf-8')
EOF
python -m olmocr.bench.benchmark --dir olmOCR-bench/bench_data --candidate unpdf --bootstrap_samples 200
```

<!-- benchmark-data {"benchmarks": ["odl", "olmocr"], "odl": {"mhs": 0.873, "nid": 0.934, "overall": 0.917, "teds": 0.899}, "olmocr": {"categories": {"arxiv_math": 0.6, "baseline": 87.3, "headers_footers": 47.4, "long_tiny_text": 46.2, "multi_column": 71.2, "old_scans": 13.3, "old_scans_math": 0.0, "table_tests": 61.9}, "mean": 41.0}, "rank": [6, 24], "rank_basis": "engines, submitted ones included", "speed": {"ms_per_page": 17.4}, "version": "0.70.0"} -->
