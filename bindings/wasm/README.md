# @iyulab/unpdf

High-performance PDF extraction to Markdown, text, and JSON — WebAssembly build.

## Installation

```bash
npm install @iyulab/unpdf
```

## Usage

> This package is built with `wasm-pack --target bundler`. It is an ES module and the
> WebAssembly binary is initialised for you, so there is no `init()` to await — import
> the functions and call them. Use it through a bundler (webpack, Vite, Rollup, esbuild).

### Browser / Bundler (webpack, vite)

```js
import { parse } from '@iyulab/unpdf';

const response = await fetch('document.pdf');
const bytes = new Uint8Array(await response.arrayBuffer());

const doc = parse(bytes);
console.log(doc.toMarkdown());
console.log(doc.toText());
console.log(`Pages: ${doc.pageCount()}`);
```

### With Options

```js
import { parseWithOptions, ParseOptions } from '@iyulab/unpdf';

const opts = new ParseOptions()
  .lenient()
  .withPassword("secret")
  .withPages(1, 5);

const doc = parseWithOptions(bytes, opts);
console.log(doc.toMarkdown());
```

`RenderOptions` says how the Markdown is written. With a marker before each page, `<!-- page N -->`,
a passage can be traced back to its page:

```js
import { parse, RenderOptions } from '@iyulab/unpdf';

const markdown = parse(bytes).toMarkdownWithOptions(
  new RenderOptions().withPageMarkers(true).withTableFallback('html')
);
```

### Node.js

The bundler target is an ES module, so import it rather than `require` it, and run it
through a bundler.

```js
import { parse } from '@iyulab/unpdf';
import fs from 'node:fs';

const bytes = fs.readFileSync('document.pdf');
const doc = parse(new Uint8Array(bytes));
console.log(doc.toText());
```

## API

### Functions

| Function | Signature | Description |
|----------|-----------|-------------|
| `parse` | `(data: Uint8Array) => PdfDocument` | PDF 바이트 파싱 |
| `parseWithOptions` | `(data: Uint8Array, opts: ParseOptions) => PdfDocument` | 옵션 지정 파싱 |

### PdfDocument

| Method | Returns | Description |
|--------|---------|-------------|
| `toMarkdown()` | `string` | Markdown 변환 |
| `toMarkdownWithOptions(opts: RenderOptions)` | `string` | 옵션 지정 Markdown 변환 |
| `toText()` | `string` | Plain text 변환 |
| `toJson()` | `string` | JSON 변환 |
| `pageCount()` | `number` | 총 페이지 수 |
| `metadata()` | `string` | 메타데이터 JSON |
| `omissions()` | `string` | 출력에서 빠진 것의 JSON: `[{reason, unit, count, lost, option}]`. `lost` 가 참이면 읽지 못해 빠진 것이다. 알려진 것이 없으면 빈 배열 |

### ParseOptions

| Method | Description |
|--------|-------------|
| `new ParseOptions()` | 기본 옵션 생성 |
| `lenient()` | 오류 무시 모드 |
| `withResources(extract: boolean)` | 문서에 든 이미지 추출 (기본은 끔) |
| `withPassword(pw: string)` | 비밀번호 설정 |
| `withPages(from: number, to: number)` | 페이지 범위 설정 (1-indexed) |

### RenderOptions

| Method | Description |
|--------|-------------|
| `new RenderOptions()` | 기본 옵션 생성 |
| `withPageMarkers(enabled: boolean)` | 페이지마다 앞에 `<!-- page N -->` 표시 |
| `withTableFallback(name: string)` | 병합된 셀이 있는 표: `"markdown"`(기본) · `"html"` · `"repeat"` |
| `withFrontmatter(include: boolean)` | 메타데이터를 YAML front matter 로 시작 |
| `withMaxHeadingLevel(level: number)` | 가장 깊은 제목 수준 (1–6) |
| `withLineBreaks(preserve: boolean)` | 문단 안 줄바꿈 유지 |
| `withCleanup(name: string)` | `"none"` · `"minimal"` · `"standard"`(기본) · `"aggressive"` |

## License

MIT
