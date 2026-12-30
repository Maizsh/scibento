export const mountains = (() => {
  let s =
    '<defs><linearGradient id="fog" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#abcdb9" stop-opacity=".3"/><stop offset="1" stop-color="#387c69" stop-opacity=".2"/></linearGradient></defs>';
  for (let k = 0; k < 3; k++) {
    let top = [];
    for (let x = 0; x <= 660; x += 3) {
      let h =
        130 +
        k * 36 -
        80 * Math.exp(-(((x - 438 - k * 92) / 98) ** 2)) -
        29 * Math.sin((x + k * 68) / 48) -
        13 * Math.cos(x / 21 + k) -
        6 * Math.sin(x / 13) -
        4 * Math.cos(x / 7 + k);
      top.push(h);
    }
    s +=
      '<path d="M0 260 ' +
      top.map((y, i) => i * 3 + "," + y.toFixed(1)).join(" ") +
      ' V260Z" fill="url(#fog)"/>';
    for (let j = 0; j < 35; j++)
      s +=
        '<polyline fill="none" stroke="#347c67" stroke-width=".8" opacity="' +
        (0.23 + k * 0.12) +
        '" points="' +
        top
          .map(
            (y, i) =>
              i * 3 +
              "," +
              (y + j * 4 + Math.sin(i / 13 + k) * j * 0.7).toFixed(1),
          )
          .join(" ") +
        '"/>';
  }
  return (
    s +
    '<g stroke="#226953" fill="none"><circle cx="455" cy="69" r="50" opacity=".19"/><circle cx="455" cy="69" r="33" opacity=".28"/><circle cx="455" cy="69" r="16" opacity=".5"/><circle cx="455" cy="69" r="5" fill="#24715a"/><path d="M455 69 V201" stroke-dasharray="3 4" opacity=".4"/></g>'
  );
})();
