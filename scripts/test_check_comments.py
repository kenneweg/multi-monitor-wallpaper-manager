import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SPEC = importlib.util.spec_from_file_location('check_comments', Path(__file__).with_name('check-comments.py'))
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)


class CommentPolicyTests(unittest.TestCase):
    def assert_clean(self, path, source):
        self.assertEqual(checker.check(path, source), [])

    def assert_forbidden(self, path, source, line=1):
        errors = checker.check(path, source)
        self.assertTrue(errors)
        self.assertEqual(errors[0][0], line)

    def test_rust_literals_and_lifetimes(self):
        self.assert_clean('a.rs', '''let url = "https://example.org";
let escaped = "\\\"//";
let raw = r###"/* // " #"###;
let bytes = br#"//"#;
let ch = '/'; let quote = '\\''; let byte = b'/';
fn borrow<'a>(s: &'a str) -> &'a str { s }
''')
        self.assert_forbidden('a.rs', 'let s = r#"//"#; // forbidden')
        self.assert_forbidden('a.rs', '/* nested /* comment */ still comment */')
        self.assert_forbidden('a.rs', '/// Documentation')
        self.assert_forbidden('a.rs', '//! Documentation')
        self.assert_clean('a.rs', '// EXTERNAL: Windows owns this memory.\nunsafe { f(); }')
        self.assert_clean('a.rs', '#[allow(dead_code)]\nfn f() {}')

    def test_powershell_strings_and_here_strings(self):
        self.assert_clean('a.ps1', '''$a = '# text'; $b = "`"# text"; $c = 'it''s # text'
$a = @'
# literal
'@
$b = @"
<# literal #>
"@
Write-Output `#literal
#Requires -Version 5.1
''')
        self.assert_forbidden('a.ps1', "$a = '# literal' # comment")
        self.assert_forbidden('a.ps1', '<# comment #>')
        self.assert_forbidden('a.ps1', '#Requires whatever')
        self.assert_clean('a.ps1', '# INTERNAL: The caller owns this state.')

    def test_powershell_add_type_here_string(self):
        for command in ['Add-Type -TypeDefinition ', 'Add-Type `\n -TypeDefinition ']:
            for comment in ['// planted', '/* planted */', '/* EXTERNAL: Unclosed\n*/']:
                with self.subTest(command=command, comment=comment):
                    source = command + "@'\nclass A {\n  " + comment + "\n}\n'@"
                    self.assert_forbidden('a.ps1', source, command.count('\n') + 3)
        self.assert_clean('a.ps1', "Add-Type -TypeDefinition @'\n// EXTERNAL: Windows owns this handle.\nclass A {}\n'@")
        self.assert_clean('a.ps1', "$text = @'\n// literal\n'@")

    def test_python_tokenize_and_docstrings(self):
        self.assert_clean('a.py', '''s = "# text"\ns = """# text\nsecond line"""\n''')
        self.assert_clean('a.py', '#!/usr/bin/env python3\n# coding: utf-8\nx = 1')
        self.assert_forbidden('a.py', 'x = "#"\n# comment', 2)
        self.assert_forbidden('a.py', '"""Documentation"""')
        self.assert_forbidden('a.py', 'def f():\n    """Documentation"""\n    pass', 2)
        for literal in ['"""prose"""', "b'prose'", "f'prose'"]:
            with self.subTest(literal=literal):
                self.assert_forbidden('a.py', 'x = 1\n' + literal, 2)
        self.assert_clean('a.py', 'x = 1\nprint("text")\n')
        self.assert_forbidden('a.py', 'x = 1\n#!/usr/bin/env python3', 2)
        self.assert_clean('a.py', 'x = 1\ny = 2\nimport os  # noqa: F401\nimport a, b  # noqa: E401, F401')
        for directive in ['# noqa', '# noqa:', '# noqa: F401 unused import']:
            with self.subTest(directive=directive):
                self.assert_forbidden('a.py', directive)
        self.assert_clean('a.py', '# EXTERNAL: A tool requires this layout.')

    def test_inno_sections_and_pascal(self):
        self.assert_clean('a.iss', '''#define AppExe "path"
[Setup]
AppId={{ABC}
URL=https://example.org
[Files]
Source: "{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
[Code]
s := 'https://example.org; { literal } (* text *) it''s';
''')
        for comment in ['{ comment }', '(* comment *)', '// comment']:
            with self.subTest(comment=comment):
                self.assert_forbidden('a.iss', '[Code]\n' + comment, 2)
        for prefix in [
            "[Setup]\nAppComments=Stillshift's installer\n[Code]\n",
            '[Setup]\nAppComments=19" display\n[Code]\n',
            "[Code]\ns := 'unterminated\n",
            '[Code]\nx :=\n  [a, b];\n',
            '[Code]\nx :=\n  [a]\n  + [b];\n',
        ]:
            for comment in ['{ comment }', '// comment']:
                with self.subTest(prefix=prefix, comment=comment):
                    self.assert_forbidden('a.iss', prefix + comment, prefix.count('\n') + 1)
        self.assert_clean('a.iss', '[Code]\nx := 1;\n[Run]\nFilename: "{app}\\a.exe"\n')
        self.assert_forbidden('a.iss', '[Setup]\n ; section comment', 2)
        self.assert_clean('a.iss', '[Code]\n{ EXTERNAL: Inno calls this before replacement. }')
        self.assert_clean('a.iss', '; INTERNAL: This fixture uses an isolated directory.')

    def test_yaml(self):
        self.assert_clean('a.yml', '''url: https://example.org/#fragment
value: '# text'
quoted: "escaped \\"# text"
script: |
  # literal YAML data
  echo '# data'
next: true
''')
        self.assert_clean('a.yml', '{"key":"literal # data"}')
        self.assert_forbidden('a.yml', 'value: "# data" # comment')
        self.assert_forbidden('a.yml', "value: it's plain # comment")
        self.assert_forbidden('a.yml', 'run: echo "text" # comment')
        self.assert_forbidden('a.yaml', 'value: > # comment\n  text')
        self.assert_forbidden('a.yml', 'script: |\n  text\n# comment', 3)
        self.assert_clean('a.yml', '# INTERNAL: The caller selects the platform.')

    def test_yaml_run_block(self):
        self.assert_forbidden('a.yml', 'steps:\n  - run: |\n      echo a\n      # planted\n      echo b', 4)
        self.assert_forbidden('a.yml', '  - name: a\n    run: >-\n      # planted\n', 3)
        self.assert_clean('a.yml', 'run: |\n  echo "#a"\n  # INTERNAL: The next step reads this file.\n')

    def test_yaml_block_scalar_boundaries(self):
        self.assert_forbidden('a.yml', '  - run: |\n      echo a\n    # planted\n    env:\n      A: b', 3)
        self.assert_forbidden('a.yml', '  - text: |\n      data\n    env: b # planted', 3)
        self.assert_forbidden('a.yml', 'text: |\n    data\n  # planted\nnext: b', 3)
        self.assert_forbidden('a.yml', 'text: |2-\n    "data\n  data\n# planted', 4)
        self.assert_forbidden('a.yml', 'text: |\nnext: b # planted', 2)
        self.assert_clean('a.yml', '- |\n  # data\n- text: |2-\n      # data\n    # data\n- b')

    def test_toml(self):
        self.assert_clean('a.toml', '''url = "https://example.org/#fragment"
a = '# text'
b = """# multiline
# literal"""
c = ''' + "'''# literal\n# literal'''" + '\n')
        self.assert_forbidden('a.toml', 'a = "# data" # comment')
        self.assert_clean('a.toml', '# EXTERNAL: The tool requires this target.')

    def test_xml(self):
        for suffix in ['svg', 'manifest']:
            with self.subTest(suffix=suffix):
                self.assert_clean('a.' + suffix, '<root url="https://example.org/#fragment" value="&lt;!-- text -->"/>')
                self.assert_clean('a.' + suffix, '<root><![CDATA[<!-- literal -->]]></root>')
                self.assert_forbidden('a.' + suffix, '<root>\n<!-- comment -->\n</root>', 2)
                self.assert_forbidden('a.' + suffix, "<text>it's</text>\n<!-- comment -->", 2)
                self.assert_forbidden('a.' + suffix, '<text>19" display</text>\n<!-- comment -->', 2)
                self.assert_forbidden('a.' + suffix, "<?note it's data?>\n<!-- comment -->\n<a b='c'/>", 2)
                self.assert_clean('a.' + suffix, "<root a='> <!-- literal -->' b=\"it's\"/>")
                self.assert_clean('a.' + suffix, '<!-- EXTERNAL: The host requires this value. -->')
                self.assert_forbidden('a.' + suffix, '<!-- EXTERNAL: A constraint.\nAnother line. -->')

    def test_rc(self):
        self.assert_clean('a.rc', '#include <windows.h>\nVALUE "URL", "https://example.org"')
        self.assert_forbidden('a.rc', '/* comment */')
        self.assert_forbidden('a.rc', '// comment')
        self.assert_clean('a.rc', '// EXTERNAL: Windows reads this resource.')

    def test_gitignore(self):
        self.assert_clean('.gitignore', '/target/\nfile#name\n\\#literal\n')
        self.assert_forbidden('.gitignore', '# comment')
        self.assert_clean('.gitignore', '# INTERNAL: Generated files stay local.')

    def test_policy_labels_require_text_and_single_line(self):
        for source in ['// EXTERNAL:', '// INTERNAL: ', '/* EXTERNAL: text\n */', '/* INTERNAL: text /* nested */ */', '/* EXTERNAL: Unclosed comment']:
            with self.subTest(source=source):
                self.assert_forbidden('a.rs', source)

    def test_unknown_type_and_exemptions(self):
        with self.assertRaises(ValueError):
            checker.check('new.js', '// comment')
        for path in ['README.md', 'LICENSE', 'Cargo.lock', 'image.png', 'icon.ico']:
            self.assertIsNone(checker.language_for(path))

    def test_cli_rejects_planted_comment_and_unknown_tracked_file(self):
        script = Path(checker.__file__).resolve()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(['git', 'init', '-q', directory], check=True)
            source = root / 'main.rs'
            source.write_text('fn main() {}\n')
            subprocess.run(['git', 'add', 'main.rs'], cwd=root, check=True)
            def run_check():
                return subprocess.run([sys.executable, str(script)], cwd=root, capture_output=True, text=True)
            self.assertEqual(run_check().returncode, 0)
            source.write_text('fn main() {}\n// planted comment\n')
            result = run_check()
            self.assertEqual(result.returncode, 1)
            self.assertIn('main.rs:2:', result.stdout)
            source.write_text('fn main() {}\n')
            (root / 'new.js').write_text('const value = 1;\n')
            subprocess.run(['git', 'add', 'new.js'], cwd=root, check=True)
            result = run_check()
            self.assertEqual(result.returncode, 1)
            self.assertIn('new.js:1: unknown file type', result.stdout)


if __name__ == '__main__':
    unittest.main()
