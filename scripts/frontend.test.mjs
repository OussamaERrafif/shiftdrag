import { test } from "node:test";
import assert from "node:assert/strict";
import { cropRectangle } from "../frontend/crop.mjs";
import { hit } from "../frontend/wheel-drawing.mjs";

test("wheel cancels at the center and outside its ring", () => {
  assert.equal(hit(190, 190, 8), null);
  assert.equal(hit(190, 20 - 1, 8), null);
  assert.equal(hit(190, 67, 0), null);
  assert.equal(hit(190, 67, 1), 0);
});

test("wheel geometry assigns every segment and preserves the first segment across page sizes", () => {
  for (let count = 1; count <= 8; count++) {
    for (let index = 0; index < count; index++) {
      const angle = -Math.PI / 2 + index * 2 * Math.PI / count;
      const point = [190 + 123 * Math.cos(angle), 190 + 123 * Math.sin(angle)];
      assert.equal(hit(...point, count), index);
    }
  }
});

test("crop geometry snaps to source pixels when dragging in either direction", () => {
  const expected = { x: 10, y: 7, width: 50, height: 30 };
  const start = [10 / 80, 7 / 60];
  const end = [60 / 80, 37 / 60];
  assert.deepEqual(cropRectangle(start, end, 80, 60), expected);
  assert.deepEqual(cropRectangle(end, start, 80, 60), expected);
  assert.deepEqual(cropRectangle([-1, -2], [2, 1.5], 80, 60), { x: 0, y: 0, width: 80, height: 60 });
});
