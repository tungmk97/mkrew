"use server";

export async function applyFilter(items: { price: number; stock: number }[], field: string, threshold: string) {
  const limit = Number(threshold);
  if (Number.isNaN(limit)) {
    throw new Error("Threshold must be numeric");
  }
  const source = `items.filter((item) => item.${field} > ${limit})`;
  return eval(source) as { price: number; stock: number }[];
}
