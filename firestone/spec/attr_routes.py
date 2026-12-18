"""
Per-value routes on an attribute, e.g. ``/books/{book_id}/tags/{tag}``.

A ``schema`` block on an attribute normally replaces the attribute's own routes with
those of an embedded resource. A block flagged ``extends_attribute: true`` adds routes
for the individual values instead, and leaves the attribute exactly as it was.

The block is lifted out of the attribute before anything is generated, so no generator
has to know to look past it. Those that support it find it next to ``items``, under
``LIFTED``.
"""

import copy
import logging

from firestone.spec import _base as spec_base

_LOGGER = logging.getLogger(__name__)

#: The flag, on an attribute's ``schema`` block.
FLAG = "extends_attribute"

#: Where lifted blocks are kept on the schema that declared them, by attribute name.
LIFTED = "attr_routes"

#: The methods a single value of an attribute supports.
HTTP_METHODS = ["delete", "get", "head", "put"]


class InvalidAttributeRoutes(Exception):
    """An extends_attribute block cannot be turned into routes."""


def _check(where: str, prop: dict, block: dict):
    """Reject a block that would generate nothing, or something misleading."""
    if not any(key in prop for key in ("type", "$ref", "allOf", "anyOf", "oneOf")):
        raise InvalidAttributeRoutes(
            f"{where}: {FLAG} adds to an attribute, but this one has no 'type' of its own"
        )

    key = block.get("key")
    if not isinstance(key, dict) or not key.get("name"):
        raise InvalidAttributeRoutes(f"{where}: {FLAG} needs a 'key' with a 'name'")

    items = block.get("items")
    if not isinstance(items, dict) or "type" not in items:
        raise InvalidAttributeRoutes(f"{where}: {FLAG} needs 'items' with a 'type'")

    methods = block.get("methods") or {}
    for level in ("resource", "instance_attrs"):
        if methods.get(level):
            raise InvalidAttributeRoutes(
                f"{where}: {FLAG} only adds instance routes, so methods.{level} must be empty"
            )

    instance = methods.get("instance")
    if not instance:
        raise InvalidAttributeRoutes(
            f"{where}: {FLAG} needs at least one method in methods.instance"
        )
    unknown = sorted(set(instance) - set(HTTP_METHODS))
    if unknown:
        raise InvalidAttributeRoutes(
            f"{where}: methods.instance does not support {', '.join(unknown)} with {FLAG}; "
            f"use {', '.join(HTTP_METHODS)}"
        )


def _lift(schema: dict, where: str, keep: bool):
    """Lift the blocks of one schema, and of any resource embedded in it."""
    items = schema.get("items")
    properties = items.get("properties") if isinstance(items, dict) else None
    for name, prop in (properties or {}).items():
        block = prop.get("schema") if isinstance(prop, dict) else None
        if not isinstance(block, dict):
            continue
        if not block.get(FLAG):
            _lift(block, f"{where}.{name}", keep)
            continue

        _check(f"{where}.{name}", prop, block)
        del prop["schema"]
        if keep:
            schema.setdefault(LIFTED, {})[name] = block


def lift(rsrc_data: list, keep: bool = False) -> list:
    """Return a copy of the resource data with the flagged blocks out of the attributes.

    :param list rsrc_data: the resource data, as loaded from the resource files
    :param bool keep: keep the blocks under ``LIFTED``, for a generator that supports
        them, rather than dropping them
    :return: a deep copy, in which every attribute reads as if it had no block
    :rtype: list
    """
    cleaned = copy.deepcopy(rsrc_data)
    for rsrc in cleaned:
        _lift(rsrc["schema"], rsrc["kind"], keep)

    return cleaned


def routes(rsrc_name: str, schema: dict, instance_baseurl: str) -> list:
    """Describe the per-value routes of a lifted schema.

    :param str rsrc_name: the singular name of the resource, as used for its component
    :param dict schema: the schema, as returned by :func:`lift` with ``keep`` set
    :param str instance_baseurl: the path of an instance of the resource
    :return: a description for each attribute that has such routes
    :rtype: list
    """
    described = []
    for attr, block in schema.get(LIFTED, {}).items():
        key = block["key"]
        param = f"{{{key['name']}}}"
        if param in instance_baseurl:
            raise InvalidAttributeRoutes(
                f"{rsrc_name}.{attr}: the key '{key['name']}' is already used in "
                f"{instance_baseurl}, give it another name"
            )

        item = {name: block["items"][name] for name in block["items"] if name != "descriptions"}
        # The parent's name is part of it, as two resources may well have an attribute
        # of the same name. Anything but an object is simple enough to inline.
        component = f"{rsrc_name}_{attr}_item" if item["type"] == "object" else None
        fields = [name for name in item.get("properties", {}) if name != key["name"]]

        described.append(
            {
                "attr": attr,
                "key": key,
                "path": f"{instance_baseurl}/{attr}/{param}",
                "methods": [
                    method for method in HTTP_METHODS if method in block["methods"]["instance"]
                ],
                "descriptions": (block.get("descriptions") or {}).get("instance") or {},
                "block": block,
                "item": item,
                "component": component,
                # With nothing in an item but its key, the path already says it all.
                "has_body": bool(fields),
            }
        )

    return described


def _one_line(text: str) -> str:
    """Flatten text for a comment or a help string, where a newline would end it."""
    return " ".join(str(text or "").split())


#: What each method is called on the command line. The key is the value being put, so
#: a PUT reads as adding it. HEAD has no output, so it gets no command.
_OP_NAMES = {"put": "add", "delete": "remove", "get": "get"}


def _cli_op(rsrc_name: str, route: dict, method: str, keys: list, get_params, to_attrs) -> dict:
    """Describe the command for one method of a per-value route."""
    name = _OP_NAMES[method]
    key_name = route["key"]["name"]
    properties = route["item"].get("properties", {})
    params = get_params(route["path"], method, route["block"], keys=keys)

    path_attrs = to_attrs(
        [param for param in params if param["in"] == "path"],
        key_names=[key["name"] for key in keys],
    )
    query_attrs = to_attrs([param for param in params if param["in"] == "query"])
    body_attrs = []
    if method == "put" and route["has_body"]:
        body_attrs = to_attrs(
            [
                {"name": field, "schema": properties[field], **properties[field]}
                for field in properties
                if field != key_name
            ],
            required=route["item"].get("required", []),
        )
    for attr in [*query_attrs, *body_attrs]:
        attr["description"] = _one_line(attr["description"])

    return {
        "name": name,
        "id": spec_base.get_opid(route["path"], method),
        "description": _one_line(
            route["descriptions"].get(method)
            or f"{name.capitalize()} operation for {rsrc_name} {route['attr']}"
        ),
        "is_delete": method == "delete",
        # In the order of the path, rather than by name like the other commands
        "path_attrs": path_attrs,
        "query_attrs": query_attrs,
        "body_attrs": body_attrs,
        # A key the item declares has to be filled in from the path
        "body_key": key_name if body_attrs and key_name in properties else None,
        "body_model": route["component"] if body_attrs else None,
    }


# pylint: disable=too-many-arguments
def cli_groups(
    rsrc_name: str,
    schema: dict,
    instance_baseurl: str,
    keys: list,
    get_params,
    to_attrs,
) -> list:
    """Describe the nested command groups for the per-value routes.

    :param str rsrc_name: the singular name of the resource
    :param dict schema: the schema, as returned by :func:`lift` with ``keep`` set
    :param str instance_baseurl: the path of an instance of the resource
    :param list keys: the keys in that path
    :param get_params: :func:`firestone.spec.openapi.get_params`
    :param to_attrs: the ``params_to_attrs`` of the CLI generator asking
    :return: a group for each attribute with operations that have a command
    :rtype: list
    """
    groups = []
    for route in routes(rsrc_name, schema, instance_baseurl):
        ops = [
            _cli_op(rsrc_name, route, method, [*keys, route["key"]], get_params, to_attrs)
            for method in route["methods"]
            if method in _OP_NAMES
        ]
        if ops:
            groups.append(
                {
                    "name": route["attr"],
                    "command": route["attr"].replace("_", "-"),
                    "operations": sorted(ops, key=lambda op: op["name"]),
                }
            )

    return groups
