import type { ITheme, Terminal } from "@xterm/xterm";

// Keep the 16 ANSI slots distinct. Codex may also emit explicit RGB colors.
const ansi = {
  light: {
    black: "#202825",
    red: "#ad3342",
    green: "#176951",
    yellow: "#885500",
    blue: "#285eae",
    magenta: "#89468e",
    cyan: "#006975",
    white: "#e1e8e5",
    brightBlack: "#606c67",
    brightRed: "#c02a3e",
    brightGreen: "#087652",
    brightYellow: "#996000",
    brightBlue: "#2569c0",
    brightMagenta: "#9640a1",
    brightCyan: "#007581",
    brightWhite: "#ffffff",
  },
  dark: {
    black: "#191a1d",
    red: "#ef8792",
    green: "#83d7b1",
    yellow: "#e8c37f",
    blue: "#91baff",
    magenta: "#ce9fe9",
    cyan: "#7ccfd7",
    white: "#d8dce3",
    brightBlack: "#959baa",
    brightRed: "#ffa4ab",
    brightGreen: "#9de7c5",
    brightYellow: "#ffda91",
    brightBlue: "#adcaff",
    brightMagenta: "#e1b5ff",
    brightCyan: "#91e2e8",
    brightWhite: "#ffffff",
  },
};

export function terminalTheme(mode: keyof typeof ansi): ITheme {
  const style = getComputedStyle(document.documentElement);
  const token = (name: string) => style.getPropertyValue(name).trim();
  const light = mode === "light";
  return {
    ...ansi[mode],
    background: token("--bg"),
    foreground: token("--text"),
    cursor: token("--focus"),
    cursorAccent: token("--bg"),
    selectionBackground: light ? "#17695136" : "#83d7b14d",
    selectionInactiveBackground: light ? "#17695120" : "#83d7b12b",
    scrollbarSliderBackground: light ? "#344c422e" : "#b8bdc933",
    scrollbarSliderHoverBackground: light ? "#344c4259" : "#b8bdc95c",
    scrollbarSliderActiveBackground: light ? "#344c427a" : "#b8bdc985",
  };
}

// https://contour-terminal.org/vt-extensions/color-palette-update-notifications/
// Only send unsolicited reports when the running program has opted in.
export function observePalette(
  terminal: Terminal,
  current: () => keyof typeof ansi,
) {
  let subscribed = false;
  const report = () => {
    terminal.input(
      current() === "dark" ? "\x1b[?997;1n" : "\x1b[?997;2n",
      false,
    );
  };
  for (const final of ["h", "l"]) {
    terminal.parser.registerCsiHandler({ prefix: "?", final }, (params) => {
      if (params.includes(2031)) subscribed = final === "h";
      // Let xterm handle other modes in the same sequence.
      return false;
    });
  }
  terminal.parser.registerCsiHandler({ prefix: "?", final: "n" }, (params) => {
    if (params.length !== 1 || params[0] !== 996) return false;
    report();
    return true;
  });
  return () => {
    if (subscribed) report();
  };
}
