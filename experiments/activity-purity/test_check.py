from pathlib import Path
import unittest

from check import Rejected, check


def module(body, declarations=""):
    return f"""
{declarations}
return {{
    api_version = 1,
    id = 'test.activity',
    keys = function(input, data)
        {body}
    end,
}}
"""


class PurityProfileTests(unittest.TestCase):
    def test_accepts_fresh_table_building_and_read_only_inputs(self):
        check(module("""
            local result = {}
            for i, contact in ipairs(input.contacts) do
                local call = upper(contact.call)
                result[i] = {call, data.band, DEFAULT_MODE}
            end
            return result
        """, """
            local DEFAULT_MODE = 'CW'
            local function upper(s)
                return (s or ''):upper()
            end
        """))

    def test_accepts_local_scalar_updates_and_branches(self):
        check(module("""
            local count = 0
            for key, value in pairs(data.points) do
                if key == input.mode then
                    count = count + value
                end
            end
            return count
        """))

    def test_accepts_a_named_export(self):
        check("""
            local function lookup(input)
                return {{input.call}}
            end
            return {api_version = 1, id = 'test.activity', keys = lookup}
        """)

    def test_rejects_unproven_state_and_operations(self):
        cases = [
            ("counter = 1", "", "writable local"),
            ("counter = counter + 1", "local counter = 0", "writable local"),
            ("return counter", "local counter = {}", "immutable scalar"),
            ("input.count = 1", "", "fresh local constructor"),
            ("local copy = input; copy.count = 1", "", "fresh local constructor"),
            ("local copy = {}; local alias = copy; alias.count = 1", "", "fresh local constructor"),
            ("local copy = {}; copy = input; copy.count = 1", "", "writable local"),
            ("local copy = {input}; copy[1].count = 1", "", "nested table writes"),
            ("table.insert(input, 1)", "", "fresh local constructor"),
            ("return input.fn()", "", "indirect function calls"),
            ("return math.random()", "", "library operation"),
            ("return string.format('%p', input)", "", "library operation"),
            ("return _ENV", "", "outside local inputs"),
            ("local _ENV = input; return _ENV", "", "shadowing"),
            ("return 1", "--[[ comment ]] counter = 1", "long comments"),
            ("return 1", "--[=[ comment ]=] counter = 1", "long comments"),
        ]
        for body, declarations, message in cases:
            with self.subTest(body=body, declarations=declarations):
                with self.assertRaisesRegex(Rejected, message):
                    check(module(body, declarations))

    def test_rejects_incomplete_source(self):
        for incomplete in ["", "return {", module("return {")]:
            with self.subTest(incomplete=incomplete):
                with self.assertRaises(Rejected):
                    check(incomplete)

    def test_reports_shared_blocker_for_bundled_packages(self):
        directory = Path(__file__).resolve().parents[2] / "activities"
        common = (directory / "common.lua").read_text(encoding="utf-8")
        for name in ["field-day-2026.lua", "cqp-2026.lua", "pota-2026.lua"]:
            with self.subTest(activity=name):
                source = common + "\n" + (directory / name).read_text(encoding="utf-8")
                with self.assertRaisesRegex(Rejected, "fresh local constructor, found 'issues'"):
                    check(source)


if __name__ == "__main__":
    unittest.main()
