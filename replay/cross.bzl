"""Expose the replay crate and its actual transitive Rattle dependencies."""

load("@rattle//bazel:rules.bzl", "CrateInfo")

def _inputs(ctx):
    crate = ctx.attr.binary[CrateInfo]
    files = []
    for group in [crate.mir, crate.unoptimized_objects]:
        for src in group.to_list():
            dst = ctx.actions.declare_file(ctx.label.name + "/" + src.basename)
            ctx.actions.symlink(output = dst, target_file = src)
            files.append(dst)
    return [DefaultInfo(files = depset(files))]

cross_inputs = rule(
    implementation = _inputs,
    attrs = {"binary": attr.label(providers = [CrateInfo], mandatory = True)},
)
