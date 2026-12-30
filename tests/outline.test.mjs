import test from "node:test";
import assert from "node:assert/strict";
import { buildOutline, changeSpan } from "../src/features/latex/outline.ts";
test("outline follows nested inputs once, skipping comments, examples and missing files", () => {
  const files = new Map([
    [
      "main.tex",
      String.raw`% \section{ignore}
\begin{abstract}
\input{sections/a}
\include{missing}
\section{第二部分}
\bibliography{references}
\end{document}
\section{ignore}`,
    ],
    [
      "sections/a.tex",
      String.raw`\section{第一部分}
\input{b}`,
    ],
    [
      "sections/b.tex",
      String.raw`\begin{verbatim}
\section{ignore}
\end{verbatim}
\subsection{数据}
\input{main}`,
    ],
  ]);
  const headings = buildOutline("main.tex", files);
  assert.deepEqual(
    headings.map((h) => h.number + h.title),
    ["摘要", "1第一部分", "1.1数据", "2第二部分", "参考文献"],
  );
  assert.equal(headings[2].line, 4);
});
test("chapter comparison retains additions and deletions", () => {
  assert.deepEqual(changeSpan("a\nb\nc", "a\nc"), {
    line: 2,
    old: "b",
    next: "",
  });
  assert.deepEqual(changeSpan("a\nc", "a\nb\nc"), {
    line: 2,
    old: "",
    next: "b",
  });
});
