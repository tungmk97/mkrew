"use server";

import { z } from "zod";

const ruleSchema = z.object({
  condition: z.string().min(1).max(500),
  total: z.coerce.number(),
});

export async function testDiscountRule(formData: FormData): Promise<boolean> {
  const { condition, total } = ruleSchema.parse(Object.fromEntries(formData));
  const predicate = new Function("total", `return (${condition});`) as (t: number) => unknown;
  return Boolean(predicate(total));
}
