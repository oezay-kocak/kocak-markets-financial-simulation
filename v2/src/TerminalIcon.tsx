const paths: Record<string,string> = {
  markets: "M3 17l5-6 4 3 8-10M3 21h18",
  forex: "M4 7h16m-4-4 4 4-4 4M20 17H4m4-4-4 4 4 4",
  bonds: "M6 3h12v18l-3-2-3 2-3-2-3 2V3zm3 5h6m-6 4h6",
  portfolio: "M4 7h16v13H4V7zm4 0V4h8v3M4 12h16m-11 0v3h6v-3",
  macro: "M4 20V9h4v11m4 0V4h4v16m4 0V12h2v8M2 21h22",
  supply: "M3 4h6v6H3V4zm12 10h6v6h-6v-6M9 7h9v7M6 10v7h9",
  trade: "M3 6l6-3 6 3 6-3v15l-6 3-6-3-6 3V6zm6-3v15m6-12v15",
  global: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M3 12h18M12 3c-5 5-5 13 0 18 5-5 5-13 0-18",
  news: "M5 4h15v16H5V4zM2 8v12h3m3-12h9m-9 4h9m-9 4h5",
  calendar: "M4 5h16v16H4V5zm0 5h16M8 2v6m8-6v6m-9 6h3m4 0h3m-10 4h3"
};
export function TerminalIcon({ name }: { name: string }) {
  return <svg width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={paths[name] ?? paths.markets} /></svg>;
}
