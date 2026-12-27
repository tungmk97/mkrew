const vm = require('vm');

interface Ctx {
  request: { body: { celsius?: unknown } };
  body?: unknown;
  throw(status: number, message: string): never;
}

const conversion = new vm.Script('(celsius * 9) / 5 + 32');

function convertTemperature(ctx: Ctx): void {
  const celsius = Number(ctx.request.body.celsius);
  if (Number.isNaN(celsius)) {
    ctx.throw(422, 'celsius must be numeric');
  }

  ctx.body = { fahrenheit: conversion.runInNewContext({ celsius }) };
}

module.exports = { convertTemperature };
