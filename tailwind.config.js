export default {
  content: ["./index.html", "./src/**/*.{vue,ts}"],
  theme: {
    extend: {
      colors: {
        bg: "var(--bg)",
        panel: "var(--panel)",
        line: "var(--line)",
        fg: "var(--fg)",
        dim: "var(--dim)",
        accent: "var(--accent)",
      },
    },
  },
  plugins: [],
};
