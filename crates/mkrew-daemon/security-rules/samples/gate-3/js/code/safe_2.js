'use server';

import { getProducts } from '@/lib/products';

const OPERATORS = {
  gt: (a, b) => a > b,
  lt: (a, b) => a < b,
  eq: (a, b) => a === b,
};

export async function filterProducts(formData) {
  const op = formData.get('op');
  const limit = Number(formData.get('price'));
  if (!Object.hasOwn(OPERATORS, op)) {
    return [];
  }
  const products = await getProducts();
  return products.filter((product) => OPERATORS[op](product.price, limit));
}
