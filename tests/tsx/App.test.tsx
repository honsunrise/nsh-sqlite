import { expect, open, test } from "nsh/test";

test("SQLite rolls back failed batches and closes each connection independently", async () => {
  const app = await open("./App.tsx");
  expect(app.count("text:Backend sqlite")).toBe(1);
  expect(app.count("text:Inserted 1: 草稿")).toBe(1);
  expect(app.count("text:Rollback true: 1 草稿")).toBe(1);
  expect(app.count("text:Closed true")).toBe(1);
  expect(app.count("text:Isolated true: 1")).toBe(1);
});
