#!/usr/bin/env python3
"""Check a deliberately small Lua profile for reuse of loaded activity modules."""

import argparse
from dataclasses import dataclass
from pathlib import Path
import re
import sys


KEYWORDS = set(
    "and break do else elseif end false for function goto if in local nil not or "
    "repeat return then true until while".split()
)
SCALARS = {"true", "false", "nil"}
HANDLERS = {"describe", "validate", "contact", "keys", "evaluate"}
LIBRARIES = {
    "string": {"byte", "char", "find", "gmatch", "gsub", "len", "lower",
               "match", "rep", "reverse", "sub", "upper"},
    "math": {"abs", "ceil", "floor", "max", "min", "tointeger", "type", "ult"},
    "table": {"concat"},
}
STRING_METHODS = LIBRARIES["string"] - {"char"}
CALLS = {"assert", "error", "tonumber", "tostring", "type", "select", "pairs", "ipairs"}
CALLS |= {f"{lib}.{fn}" for lib, functions in LIBRARIES.items() for fn in functions}
ITERATORS = {"pairs", "ipairs", "string.gmatch"}
RESERVED_NAMES = {"_ENV", "_G", *LIBRARIES, *(fn for fn in CALLS if "." not in fn),
                  "pairs", "ipairs"}
PRECEDENCE = {
    "or": 1, "and": 2, "<": 3, ">": 3, "<=": 3, ">=": 3, "~=": 3, "==": 3,
    "..": 4, "+": 5, "-": 5, "*": 6, "/": 6, "//": 6, "%": 6, "^": 8,
}
IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z_0-9]*")
TOKEN = re.compile(
    r'(?P<long_comment>--\[=*\[)|(?P<comment>--[^\r\n]*)|[ \t\r\n]+|'
    r'(?P<string>"(?:[^"\\\r\n]|\\[abfnrtv\\"\x27]|\\[0-9]{1,3})*"|'
    r"\x27(?:[^\x27\\\r\n]|\\[abfnrtv\\\"\x27]|\\[0-9]{1,3})*\x27)|"
    r'(?P<integer>[0-9]+)|[A-Za-z_][A-Za-z_0-9]*|'
    r'\.\.\.|\.\.|//|[<>=~]=|[{}()\[\],;.:=+*/%^#<>-]'
)


class Rejected(ValueError):
    """The source uses syntax or effects outside the reuse profile."""


@dataclass(frozen=True)
class Expression:
    # Only a table constructor itself grants permission to mutate its root.
    table: bool = False
    iterator: bool = False


def tokenize(source):
    pos = 0
    line = 1
    while pos < len(source):
        token = TOKEN.match(source, pos)
        if token is None:
            raise Rejected(f"line {line}: unsupported token near {source[pos:pos + 16]!r}")
        if token.lastgroup == "long_comment":
            raise Rejected(f"line {line}: long comments are outside the profile")
        if token.lastgroup != "comment" and not token[0].isspace():
            yield token[0], line
        pos = token.end()
        line += token[0].count("\n")
    yield "<eof>", line


class Checker:
    def __init__(self, source):
        self.tokens = list(tokenize(source))
        self.pos = 0
        self.constants = set()
        self.helpers = set()
        self.scopes = []

    @property
    def token(self):
        return self.tokens[self.pos][0]

    def reject(self, reason):
        raise Rejected(f"line {self.tokens[self.pos][1]}: {reason}")

    def take(self):
        value = self.token
        self.pos += 1
        return value

    def accept(self, token):
        if self.token == token:
            self.take()
            return True
        return False

    def expect(self, token):
        if not self.accept(token):
            self.reject(f"expected {token!r}, found {self.token!r}")

    def name(self):
        if not IDENTIFIER.fullmatch(self.token) or self.token in KEYWORDS:
            self.reject(f"expected identifier, found {self.token!r}")
        return self.take()

    def local(self, name):
        return next((scope[name] for scope in reversed(self.scopes) if name in scope), None)

    def check_new_name(self, name):
        if name in RESERVED_NAMES or name in self.helpers or name in self.constants or self.local(name) is not None:
            self.reject(f"shadowing or redeclaring {name!r} is outside the profile")

    def declare(self, name, fresh=False):
        self.check_new_name(name)
        self.scopes[-1][name] = fresh

    def is_scalar(self):
        return (
            self.token in SCALARS
            or self.token.isascii() and self.token.isdecimal()
            or self.token[0] in "\"'"
        )

    def scalar(self):
        if self.is_scalar():
            return self.take()
        self.reject("module metadata and captured constants must be immutable scalar literals")

    def check(self):
        while self.accept("local"):
            if self.accept("function"):
                name = self.name()
                self.check_new_name(name)
                self.function()
                self.helpers.add(name)
            else:
                name = self.name()
                self.check_new_name(name)
                self.expect("=")
                self.scalar()
                self.constants.add(name)
            self.accept(";")

        self.expect("return")
        self.expect("{")
        fields = set()
        while self.token != "}":
            key = self.name()
            if key in fields:
                self.reject(f"duplicate module field {key!r}")
            fields.add(key)
            self.expect("=")
            if key in {"api_version", "id"}:
                value = self.scalar()
                if (key == "api_version" and value != "1") or (key == "id" and value[0] not in "\"'"):
                    self.reject(f"invalid literal {key}")
            elif key in HANDLERS:
                if self.accept("function"):
                    self.function()
                elif self.name() not in self.helpers:
                    self.reject("export must be a directly declared helper or an inline function")
            else:
                self.reject(f"unexpected module field {key!r}")
            if not (self.accept(",") or self.accept(";")):
                break
        if not {"api_version", "id"} <= fields or not (fields & HANDLERS):
            self.reject("module needs API version, package ID, and at least one activity handler")
        self.expect("}")
        self.accept(";")
        self.expect("<eof>")

    def function(self):
        self.scopes.append({})
        self.expect("(")
        if self.token != ")":
            for name in self.names():
                self.declare(name)
        self.expect(")")
        self.block({"end"})
        self.expect("end")
        self.scopes.pop()

    def names(self):
        names = [self.name()]
        while self.accept(","):
            names.append(self.name())
        return names

    def expressions(self):
        values = [self.expression()]
        while self.accept(","):
            values.append(self.expression())
        return values

    def block(self, stop):
        while self.token not in stop:
            if self.accept(";"):
                continue
            if self.accept("return"):
                if self.token not in stop | {";"}:
                    self.expressions()
                self.accept(";")
                if self.token not in stop:
                    self.reject("return must end its block")
                return
            if self.accept("local"):
                names = self.names()
                values = self.expressions() if self.accept("=") else []
                for index, name in enumerate(names):
                    self.declare(name, index < len(values) and values[index].table)
            elif self.accept("if"):
                self.conditional()
            elif self.accept("for"):
                self.for_loop()
            else:
                self.assignment()

    def scoped_block(self, stop, names=()):
        self.scopes.append({})
        for name in names:
            self.declare(name)
        self.block(stop)
        self.scopes.pop()

    def conditional(self):
        self.expression()
        self.expect("then")
        self.scoped_block({"elseif", "else", "end"})
        while self.accept("elseif"):
            self.expression()
            self.expect("then")
            self.scoped_block({"elseif", "else", "end"})
        if self.accept("else"):
            self.scoped_block({"end"})
        self.expect("end")

    def for_loop(self):
        names = self.names()
        if self.accept("="):
            if len(names) != 1:
                self.reject("numeric loop requires one control variable")
            self.expression()
            self.expect(",")
            self.expression()
            if self.accept(","):
                self.expression()
        else:
            self.expect("in")
            if not self.expression().iterator:
                self.reject("generic loop requires a direct call to an approved iterator")
        self.expect("do")
        self.scoped_block({"end"}, names)
        self.expect("end")

    def assignment(self):
        target = self.name()
        if self.token == "(":
            self.direct_call(target)
            return
        fresh = self.local(target)
        if self.access():
            if fresh is not True:
                self.reject(f"table write requires a fresh local constructor, found {target!r}")
            if self.token in {".", "["}:
                self.reject("nested table writes are outside the profile")
        elif fresh is not False:
            self.reject(f"assignment to {target!r} requires a writable local variable")
        self.expect("=")
        self.expression()

    def access(self):
        if self.accept("."):
            self.name()
            return True
        if self.accept("["):
            self.expression()
            self.expect("]")
            return True
        return False

    def direct_call(self, name):
        if name not in self.helpers and name not in CALLS:
            self.reject(f"call to {name!r} is not a declared helper or approved builtin")
        self.arguments()

    def arguments(self):
        self.expect("(")
        if self.token != ")":
            self.expressions()
        self.expect(")")

    def expression(self, minimum=1):
        if self.token in {"not", "-", "#"}:
            self.take()
            self.expression(7)
            expression = Expression()
        else:
            expression = self.operand()

        while PRECEDENCE.get(self.token, 0) >= minimum:
            op = self.take()
            self.expression(PRECEDENCE[op] + (op not in {"..", "^"}))
            expression = Expression()
        return expression

    def operand(self):
        if self.accept("{"):
            self.constructor()
            return Expression(table=True)
        iterator = False
        if self.accept("("):
            self.expression()
            self.expect(")")
        elif self.is_scalar():
            self.scalar()
            return Expression()
        else:
            name = self.name()
            if name in LIBRARIES:
                self.expect(".")
                path = name + "." + self.name()
                if path not in CALLS:
                    self.reject(f"library operation {path!r} is outside the profile")
                self.arguments()
                iterator = path in ITERATORS
            elif self.token == "(":
                self.direct_call(name)
                iterator = name in ITERATORS
            elif self.local(name) is None and name not in self.constants:
                self.reject(f"read of {name!r} is outside local inputs and immutable constants")

        while True:
            if self.access():
                iterator = False
                continue
            if not self.accept(":"):
                break
            method = self.name()
            if method not in STRING_METHODS:
                self.reject(f"method {method!r} is outside the approved string operations")
            self.arguments()
            iterator = method == "gmatch"
        if self.token == "(":
            self.reject("indirect function calls are outside the profile")
        return Expression(iterator=iterator)

    def constructor(self):
        while self.token != "}":
            if self.accept("["):
                self.expression()
                self.expect("]")
                self.expect("=")
            elif self.token != "<eof>" and self.tokens[self.pos + 1][0] == "=":
                self.name()
                self.expect("=")
            self.expression()
            if not (self.accept(",") or self.accept(";")):
                break
        self.expect("}")


def check(source):
    try:
        Checker(source).check()
    except RecursionError as error:
        raise Rejected("checker nesting limit exceeded") from error


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sources", type=Path, nargs="+", help="files to concatenate in package order")
    args = parser.parse_args()
    try:
        check("\n".join(path.read_bytes().decode("utf-8") for path in args.sources))
    except (Rejected, OSError, UnicodeError) as error:
        print(f"INELIGIBLE: {error}", file=sys.stderr)
        return 1
    print("ELIGIBLE for the restricted reuse profile")
    return 0


if __name__ == "__main__":
    sys.exit(main())
