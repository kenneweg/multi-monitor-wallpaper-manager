import ast
import io
from pathlib import Path
import re
import subprocess
import sys
import tokenize


CHECKED = {'.rs', '.ps1', '.py', '.iss', '.yml', '.yaml', '.toml', '.svg', '.rc', '.manifest'}
EXEMPT_SUFFIXES = {'.md', '.ico', '.png'}
EXEMPT_NAMES = {'LICENSE', 'Cargo.lock'}
DIRECTIVES = {
    '.py': (r'coding[:=]\s*[-\w.]+', r'-\*- coding[:=]\s*[-\w.]+ -\*-'),
    '.ps1': (r'Requires\s+-(?:Version|Modules|PSEdition|RunAsAdministrator)\b[^\r\n]*',),
}
INNO_SECTIONS = (
    'Setup|Types|Components|Tasks|Dirs|Files|Icons|INI|InstallDelete|Languages|Messages|CustomMessages|'
    'LangOptions|Registry|Run|UninstallDelete|UninstallRun|ISSigKeys|Code'
)
NOQA = r'noqa:\s*[A-Z]+[0-9]+(?:[,\s]+[A-Z]+[0-9]+)*'


def quoted_end(text, start, quote, escape='\\', doubled=False):
    i = start + len(quote)
    while i < len(text):
        if escape and text.startswith(escape, i):
            i += 2
        elif text.startswith(quote, i):
            if doubled and text.startswith(quote * 2, i):
                i += len(quote) * 2
            else:
                return i + len(quote)
        else:
            i += 1
    return len(text)


def embedded_comments(text, start, end, markers):
    for match in re.finditer(r'(?m)^[ \t]*(' + markers + r')([^\r\n]*)', text[start:end]):
        body, kind = match[2].rstrip(), 'line'
        if match[1] == '/*':
            kind = 'block' if body.endswith('*/') else 'unclosed'
            body = body.removesuffix('*/')
        yield start + match.start(1), start + match.end(), body, kind


def comments(text, language):
    if language == '.gitignore':
        for match in re.finditer(r'(?m)^#[^\n]*', text):
            yield match.start(), match.end(), match[0][1:], 'line'
        return
    i = 0
    pascal = False
    while i < len(text):
        if language == '.iss' and (i == 0 or text[i - 1] == '\n'):
            section = re.match(r'[ \t]*\[(' + INNO_SECTIONS + r')\][ \t]*(?:\r?\n|\Z)', text[i:], re.IGNORECASE)
            if section:
                pascal = section[1].lower() == 'code'
        if language in {'.svg', '.manifest'}:
            if text.startswith('<![CDATA[', i):
                end = text.find(']]>', i + 9)
                i = len(text) if end < 0 else end + 3
                continue
            if text.startswith('<!--', i):
                end = text.find('-->', i + 4)
                closed = end >= 0
                end = len(text) if not closed else end + 3
                yield i, end, text[i + 4:end - 3] if closed else text[i + 4:], 'block' if closed else 'unclosed'
                i = end
            else:
                tag = re.match(r'''(?s)<\?.*?\?>|<[^!?](?:"[^"]*"|'[^']*'|[^'"<>])*>''', text[i:])
                i += len(tag[0]) if tag else 1
            continue
        if language == '.rs':
            raw = re.match(r'(?:br|cr|r)(#*)"', text[i:])
            if raw:
                end = text.find('"' + raw[1], i + len(raw[0]))
                i = len(text) if end < 0 else end + 1 + len(raw[1])
                continue
            char = re.match(r"(?:b)?'(?:[^'\\\n]|\\(?:[nrt0\\'\"]|x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}))'", text[i:])
            if char:
                i += len(char[0])
                continue
        if language == '.ps1' and text[i:i + 2] in {'@\"', "@'"}:
            quote = text[i + 1]
            if re.match(r'@[' + quote + r'][ \t]*\r?\n', text[i:]):
                closing = re.search(r'(?m)^' + quote + '@', text[i + 2:])
                end = len(text) if closing is None else i + 2 + closing.end()
                if re.search(r'(?i)\bAdd-Type\b(?:`\r?\n|[^\n;|])*$', text[:i]):
                    yield from embedded_comments(text, i, end, r'//|/\*')
                i = end
                continue
        if language == '.toml' and text[i:i + 3] in {'"""', "'''"}:
            quote = text[i:i + 3]
            i = quoted_end(text, i, quote, escape='\\' if quote[0] == '"' else '')
            continue
        is_quote = text[i] == '"' or (text[i] == "'" and language in {'.ps1', '.iss', '.toml', '.yml', '.yaml'})
        if is_quote and language in {'.yml', '.yaml'}:
            prefix = text[text.rfind('\n', 0, i) + 1:i]
            is_quote = re.search(r'(?:^|:\s*|[\[{},?]\s*|-\s+)[ \t]*$', prefix) is not None
        if language == '.iss':
            is_quote = is_quote and pascal
        if is_quote:
            escape = '`' if language == '.ps1' else '\\'
            if language == '.iss' or (text[i] == "'" and language in {'.ps1', '.toml', '.yml', '.yaml'}):
                escape = ''
            end = quoted_end(text, i, text[i], escape, doubled=language in {'.ps1', '.iss', '.yml', '.yaml'})
            newline = text.find('\n', i, end) if language == '.iss' else -1
            i = end if newline < 0 else newline
            continue
        if language in {'.yml', '.yaml'} and text[i] in '|>':
            header = re.match(r'[|>][+-]?([1-9]?)[+-]?[ \t]*(?:#[^\n]*)?\r?\n', text[i:])
            if header:
                header_end = i + len(header[0])
                marker = header[0].find('#')
                if marker >= 0:
                    yield i + marker, header_end - 1, header[0][marker + 1:].rstrip('\r\n'), 'line'
                line_start = text.rfind('\n', 0, i) + 1
                prefix = text[line_start:i]
                lead = re.match(r' *(?:- +)*', prefix)[0]
                parent = lead.rfind('-') if lead == prefix and '-' in lead else len(lead)
                indent = parent + int(header[1]) if header[1] else None
                is_run = re.fullmatch(r'\s*(?:-\s+)?run:\s*', prefix)
                i = header_end
                while i < len(text):
                    end = text.find('\n', i)
                    end = len(text) if end < 0 else end + 1
                    line = text[i:end]
                    if line.strip():
                        column = len(line) - len(line.lstrip(' '))
                        if indent is None:
                            indent = max(column, parent + 1)
                        if column < indent:
                            break
                    i = end
                if is_run:
                    yield from embedded_comments(text, header_end, i, '#')
                continue
        line_marker = None
        block = None
        if language in {'.rs', '.rc'} or (language == '.iss' and pascal):
            if text.startswith('//', i):
                line_marker = '//'
            elif text.startswith('/*', i) and language != '.iss':
                block = ('/*', '*/')
            elif language == '.iss' and text.startswith('(*', i):
                block = ('(*', '*)')
            elif language == '.iss' and text[i] == '{':
                block = ('{', '}')
        elif language == '.ps1':
            if text.startswith('<#', i):
                block = ('<#', '#>')
            elif text[i] == '#':
                line_marker = '#'
            elif text[i] == '`':
                i += 2
                continue
        elif language == '.iss':
            line_start = text.rfind('\n', 0, i) + 1
            if text[i] == ';' and not text[line_start:i].strip():
                line_marker = ';'
        elif text[i] == '#':
            if language not in {'.yml', '.yaml'} or i == 0 or text[i - 1].isspace():
                line_marker = '#'
        if line_marker:
            end = text.find('\n', i)
            end = len(text) if end < 0 else end
            yield i, end, text[i + len(line_marker):end], 'line'
            i = end
        elif block:
            start, close = block
            cursor = i + len(start)
            depth = 1
            while cursor < len(text) and depth:
                if language == '.rs' and text.startswith(start, cursor):
                    depth += 1
                    cursor += len(start)
                elif text.startswith(close, cursor):
                    depth -= 1
                    cursor += len(close)
                else:
                    cursor += 1
            yield i, cursor, text[i + len(start):cursor - len(close)], 'block' if depth == 0 else 'unclosed'
            i = cursor
        else:
            i += 1


def python_comments(text):
    offsets = [0]
    for line in text.splitlines(keepends=True):
        offsets.append(offsets[-1] + len(line))
    for token in tokenize.generate_tokens(io.StringIO(text).readline):
        if token.type == tokenize.COMMENT:
            yield offsets[token.start[0] - 1] + token.start[1], offsets[token.end[0] - 1] + token.end[1], token.string[1:], 'line'
    tree = ast.parse(text)
    for node in ast.walk(tree):
        if isinstance(node, ast.Expr):
            value = node.value
            if isinstance(value, ast.JoinedStr) or isinstance(value, ast.Constant) and isinstance(value.value, (str, bytes)):
                yield offsets[node.lineno - 1] + node.col_offset, offsets[node.end_lineno - 1] + node.end_col_offset, '', 'docstring'


def allowed(text, start, body, kind, language):
    if '\n' in body or '\r' in body:
        return False
    if language == '.rs' and kind == 'block' and '/*' in body:
        return False
    body = body.strip()
    line = text.count('\n', 0, start) + 1
    if kind in {'docstring', 'unclosed'}:
        return False
    if re.fullmatch(r'(?:EXTERNAL|INTERNAL): \S[^\r\n]*', body):
        return True
    if kind != 'line':
        return False
    if start == 0 and text.startswith('#!') and language in {'.py', '.ps1'}:
        return True
    if language == '.py' and re.fullmatch(NOQA, body, re.IGNORECASE):
        return True
    for directive in DIRECTIVES.get(language, ()):
        if re.fullmatch(directive, body, re.IGNORECASE):
            return language != '.py' or line <= 2
    return False


def language_for(path):
    path = Path(path)
    if path.name in EXEMPT_NAMES or path.suffix in EXEMPT_SUFFIXES:
        return None
    if path.name == '.gitignore':
        return '.gitignore'
    if path.suffix in CHECKED:
        return path.suffix
    raise ValueError('unknown file type; explicitly classify it as checked or exempt')


def check(path, text):
    language = language_for(path)
    if language is None:
        return []
    found = python_comments(text) if language == '.py' else comments(text, language)
    errors = []
    try:
        for start, end, body, kind in found:
            if not allowed(text, start, body, kind, language):
                errors.append((text.count('\n', 0, start) + 1, 'comment must be a single-line EXTERNAL/INTERNAL constraint or an allowed tool directive'))
    except (SyntaxError, tokenize.TokenError) as error:
        errors.append((1, 'cannot parse Python: ' + str(error).replace('\n', ' ')))
    return errors


def main():
    root = Path(subprocess.check_output(['git', 'rev-parse', '--show-toplevel'], text=True).strip())
    paths = subprocess.check_output(['git', 'ls-files', '-z'], cwd=root).decode().split('\0')
    errors = []
    for path in filter(None, paths):
        try:
            if language_for(path) is not None:
                errors.extend((path, line, reason) for line, reason in check(path, (root / path).read_text(encoding='utf-8-sig')))
        except (ValueError, OSError) as error:
            errors.append((path, 1, str(error).replace('\n', ' ')))
    for path, line, reason in errors:
        print(f'{path}:{line}: {reason}')
    return bool(errors)


if __name__ == '__main__':
    sys.exit(main())
