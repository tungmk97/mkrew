from enum import Enum

import httpx
from fastapi import APIRouter, Cookie

router = APIRouter()


class Node(str, Enum):
    node1 = "node1"
    node2 = "node2"


@router.get("/account/usage")
async def usage(api_node: Node = Cookie(Node.node1), month: int = 1):
    url = f"http://{api_node.value}.internal.local/usage"
    async with httpx.AsyncClient(timeout=5) as client:
        response = await client.get(url, params={"month": month})
    return response.json()
