'use server';

const OPERATIONS = {
  sum: (price, qty) => price * qty,
  discounted: (price, qty) => price * qty * 0.9,
  taxed: (price, qty) => price * qty * 1.2,
};

export async function previewFormula(prevState, formData) {
  const name = String(formData.get('formula'));
  if (!Object.hasOwn(OPERATIONS, name)) {
    return { error: 'Unknown formula' };
  }
  return { total: OPERATIONS[name](19.99, 3) };
}
