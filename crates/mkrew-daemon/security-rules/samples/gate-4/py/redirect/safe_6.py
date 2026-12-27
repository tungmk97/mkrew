from fastapi import APIRouter, Request
from fastapi.responses import RedirectResponse

router = APIRouter()


@router.get("/legacy/product")
def legacy_product(request: Request, pid: int):
    target = request.url_for("product_detail", product_id=pid)
    return RedirectResponse(target, status_code=301)


@router.get("/products/{product_id}", name="product_detail")
def product_detail(product_id: int):
    return {"id": product_id}
