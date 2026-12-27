"use server";

const SORTERS: Record<string, (a: Item, b: Item) => number> = {
  price: (a, b) => a.price - b.price,
  stock: (a, b) => a.stock - b.stock,
};

type Item = { price: number; stock: number };

export async function sortItems(items: Item[], key: string): Promise<Item[]> {
  if (!Object.hasOwn(SORTERS, key)) {
    throw new Error("Unknown sort key");
  }
  return items.toSorted(SORTERS[key]);
}
