import unittest


def helper():
    return 1


def test_helper():
    assert helper() == 1


class TestNumbers(unittest.TestCase):
    def test_case(self):
        self.assertEqual(helper(), 1)
