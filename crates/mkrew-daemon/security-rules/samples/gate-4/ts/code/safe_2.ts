"use server";

import { z } from "zod";

const ruleSchema = z.object({
  field: z.enum(["total", "items"]),
  comparator: z.enum([">", "<", "="]),
  value: z.coerce.number(),
});

export async function testDiscountRule(formData: FormData): Promise<boolean> {
  const rule = ruleSchema.parse(Object.fromEntries(formData));
  const sample = { total: 120, items: 3 };
  const actual = sample[rule.field];
  switch (rule.comparator) {
    case ">":
      return actual > rule.value;
    case "<":
      return actual < rule.value;
    default:
      return actual === rule.value;
  }
}
