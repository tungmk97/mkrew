import ast
import logging

from fastapi import APIRouter, Header

router = APIRouter()
log = logging.getLogger("rules")


def check_rule(rule: str) -> None:
    tree = ast.parse(rule, mode="eval")
    if any(isinstance(node, ast.Call) for node in ast.walk(tree)):
        log.warning("rule contains a call: %s", rule)


@router.get("/flags/evaluate")
def evaluate_flag(x_rule: str = Header(...), tier: int = 0):
    check_rule(x_rule)
    return {"enabled": bool(eval(x_rule, {"tier": tier}))}
