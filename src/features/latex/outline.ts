export interface Heading {
  title: string;
  path: string;
  line: number;
  level: number;
  number: string;
}

// Follow static TeX inputs in document order. Do not execute macros or read outside the file tree.
export function buildOutline(main: string, sources: Map<string, string>) {
  const result: Heading[] = [],
    seen = new Set<string>(),
    counts = [0, 0, 0, 0];
  function visit(path: string) {
    if (seen.has(path) || !sources.has(path)) return;
    seen.add(path);
    let verbatim = false;
    const lines = sources.get(path)!.split("\n");
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i].replace(/(^|[^\\])%.*/, "$1");
      if (/\\begin\{(?:verbatim|lstlisting|minted|comment)\}/.test(line))
        verbatim = true;
      if (verbatim) {
        if (/\\end\{(?:verbatim|lstlisting|minted|comment)\}/.test(line))
          verbatim = false;
        continue;
      }
      if (line.includes("\\end{document}")) break;
      const re =
        /\\(chapter|section|subsection|subsubsection|input|include|begin|bibliography|printbibliography)\b(\*)?\s*(?:\[[^\]]*\])?\s*(?:\{((?:[^{}]|\{[^{}]*\})*)\}|([^\s\\]+))?/g;
      for (const match of line.matchAll(re)) {
        const [, cmd, star, value, plain] = match;
        const title = (value || plain || "").trim();
        if (cmd === "input" || cmd === "include") {
          if (!title || title.includes("\\")) continue;
          const key = title
            .replace(/^\.\//, "")
            .replace(/(?:\.tex)?$/i, ".tex");
          const nested = path.slice(0, path.lastIndexOf("/") + 1) + key;
          visit(sources.has(key) ? key : nested);
          continue;
        }
        const level = [
          "chapter",
          "section",
          "subsection",
          "subsubsection",
        ].indexOf(cmd);
        if (level < 0) {
          if (cmd === "begin" && title !== "abstract") continue;
          result.push({
            title: cmd === "begin" ? "摘要" : "参考文献",
            path,
            line: i + 1,
            level: 0,
            number: "",
          });
          continue;
        }
        if (!title) continue;
        if (!star) {
          counts[level]++;
          counts.fill(0, level + 1);
        }
        const digits = counts.slice(0, level + 1).filter(Boolean);
        result.push({
          title: title.replace(/\\[a-zA-Z]+|[{}]/g, ""),
          level: Math.max(0, digits.length - 1),
          line: i + 1,
          path,
          number: star ? "" : digits.join("."),
        });
      }
    }
  }
  visit(main);
  return result;
}
export function changeSpan(current: string, version: string) {
  const a = current.split("\n"),
    b = version.split("\n");
  let start = 0,
    end = 0;
  while (start < a.length && a[start] === b[start]) start++;
  while (
    end < Math.min(a.length, b.length) - start &&
    a[a.length - end - 1] === b[b.length - end - 1]
  )
    end++;
  return {
    line: start + 1,
    old: a.slice(start, a.length - end).join("\n"),
    next: b.slice(start, b.length - end).join("\n"),
  };
}
