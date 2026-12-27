"use server";

export const calculate = async (expression: string) => {
  return eval(expression);
};
