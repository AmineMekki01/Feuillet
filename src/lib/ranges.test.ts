import { expect, test } from "vitest";
import { everyN, parseRanges } from "./ranges";

test("parseRanges reads comma-separated pieces, one output file each", () => {
  expect(parseRanges("1-3,5,8-", 10)).toEqual({ parts: [[0, 1, 2], [4], [7, 8, 9]] });
  expect(parseRanges(" 2 - 4 ", 10)).toEqual({ parts: [[1, 2, 3]] });
  expect(parseRanges("-3", 10)).toEqual({ parts: [[0, 1, 2]] });
  expect(parseRanges("5-3", 10)).toEqual({ parts: [[4, 3, 2]] }); // reversed range is allowed
  expect(parseRanges("1,,2", 10)).toEqual({ parts: [[0], [1]] }); // empty pieces are skipped
});

test("parseRanges explains what is wrong", () => {
  expect(parseRanges("11", 10)).toEqual({ error: "Page 11 does not exist (the file has 10 pages)" });
  expect(parseRanges("3-11", 10)).toEqual({ error: "Page 11 does not exist (the file has 10 pages)" });
  expect(parseRanges("2", 1)).toEqual({ error: "Page 2 does not exist (the file has 1 page)" });
  expect(parseRanges("0", 10)).toEqual({ error: "Pages start at 1" });
  expect(parseRanges("a-b", 10)).toEqual({ error: 'Could not read "a-b"' });
  expect(parseRanges("-", 10)).toEqual({ error: 'Could not read "-"' });
  expect(parseRanges("1-2-3", 10)).toEqual({ error: 'Could not read "1-2-3"' });
  expect(parseRanges("", 10)).toEqual({ error: "Type page numbers, for example 1-3,5" });
  expect(parseRanges(" , ", 10)).toEqual({ error: "Type page numbers, for example 1-3,5" });
});

test("everyN cuts into runs of n pages, the last one shorter", () => {
  expect(everyN(3, 7)).toEqual([[0, 1, 2], [3, 4, 5], [6]]);
  expect(everyN(1, 2)).toEqual([[0], [1]]);
  expect(everyN(10, 3)).toEqual([[0, 1, 2]]);
});
