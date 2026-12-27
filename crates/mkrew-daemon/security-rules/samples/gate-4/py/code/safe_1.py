import ast
import operator

from fastapi import APIRouter, HTTPException

router = APIRouter()
OPS = {ast.Add: operator.add, ast.Sub: operator.sub, ast.Mult: operator.mul, ast.Div: operator.truediv}


def evaluate(node: ast.AST) -> float:
    if isinstance(node, ast.Constant) and type(node.value) in (int, float):
        return node.value
    if isinstance(node, ast.BinOp) and type(node.op) in OPS:
        return OPS[type(node.op)](evaluate(node.left), evaluate(node.right))
    raise ValueError("unsupported expression")


@router.get("/arithmetic")
def arithmetic(expression: str):
    try:
        return {"value": evaluate(ast.parse(expression, mode="eval").body)}
    except (ValueError, SyntaxError, ZeroDivisionError, RecursionError) as exc:
        raise HTTPException(400, str(exc))
