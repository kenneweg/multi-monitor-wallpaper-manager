# Comment policy

Prefer names, functions, assertion messages and test names that explain behavior. Comments, including documentation comments and Python docstrings, are removed unless they record a constraint that a maintainer could otherwise break:

- `EXTERNAL: text` records a constraint imposed by Windows or another outside system.
- `INTERNAL: text` records a project rule the code cannot express.

Each constraint must fit on one line and contain text after the prefix. Nested comment blocks are rejected. Keep constraints scarce; do not relabel ordinary explanations.

Code-required exceptions are a shebang at the start of line 1 in Python or PowerShell, Python encoding declarations on lines 1–2, Python `# noqa: CODE` naming each suppressed rule, and PowerShell `#Requires` with Version, Modules, PSEdition or RunAsAdministrator. Rust attributes such as `#[allow(...)]`, resource compiler directives and Inno preprocessor directives are syntax, not comments. A bare `# noqa` and all other lint or tool comment directives are forbidden.

Run from any directory in the Git worktree:

```sh
python scripts/check-comments.py
python -m unittest discover -s scripts -p 'test_*.py'
```

The checker uses tracked paths and current file contents. It checks Rust, PowerShell, Python, Inno Setup, YAML, TOML, SVG, RC, manifests and `.gitignore`, including `.cargo/config.toml`. Markdown, LICENSE, Cargo.lock, PNG and ICO assets are explicitly exempt. Unknown tracked file types fail until classified. YAML block scalars and PowerShell here-strings are data, with two exceptions for embedded code: lines starting with `#` in a `run:` block, and lines starting with `//` or `/*` in a here-string written directly as an `Add-Type` argument, follow the comment rule. Trailing comments inside embedded code are not detected. Python comments use `tokenize`; Python docstrings and other bare string statements use the AST and are rejected. The remaining languages use string-aware scanners, including nested Rust blocks and Inno's section-specific syntax.

Linux CI runs the checker and its tests. Windows release builds run them before packaging. Build jobs have read-only repository permissions; the existing release publisher alone has the write permission required to upload release assets.
