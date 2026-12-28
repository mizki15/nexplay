//! Static glTF 2.0 mesh profile. No file system or URI resolution.
use anyhow::{ensure, Context, Result};
use gltf::{buffer, image, mesh::Mode};
use nexplay::TexturedMesh;

pub fn decode(bytes: &[u8]) -> Result<TexturedMesh> {
    ensure!(bytes.starts_with(b"glTF"), "expected binary glTF");
    let doc = gltf::Gltf::from_slice(bytes)?;
    let bin = doc.blob.as_deref().context("missing GLB payload")?;
    ensure!(
        doc.buffers().len() == 1
            && doc
                .buffers()
                .all(|b| matches!(b.source(), buffer::Source::Bin) && b.length() <= bin.len()),
        "only embedded buffers supported"
    );
    ensure!(
        doc.meshes().len() == 1
            && doc.skins().len() == 0
            && doc.animations().len() == 0
            && doc.extensions_required().next().is_none(),
        "expected one static mesh"
    );
    for view in doc.views() {
        ensure!(
            view.offset() <= bin.len() && view.length() <= bin.len() - view.offset(),
            "invalid buffer view"
        );
    }
    for a in doc.accessors() {
        let view = a.view().context("missing view")?;
        let stride = view.stride().unwrap_or(a.size());
        ensure!(
            a.sparse().is_none()
                && (1..=150000).contains(&a.count())
                && stride >= a.size()
                && stride <= 252
                && a.offset() <= view.length()
                && (a.count() - 1) * stride + a.size() <= view.length() - a.offset(),
            "invalid accessor"
        );
    }
    let mesh = doc.meshes().next().unwrap();
    ensure!(mesh.primitives().len() == 1, "one primitive per mesh");
    let prim = mesh.primitives().next().unwrap();
    ensure!(
        prim.mode() == Mode::Triangles && prim.morph_targets().next().is_none(),
        "static triangles only"
    );
    let reader = prim.reader(|_| Some(bin));
    let pos: Vec<_> = reader
        .read_positions()
        .context("missing positions")?
        .collect();
    let mut vertices = vec![];
    let material = prim.material().pbr_metallic_roughness();
    let tex = material.base_color_texture();
    let uv: Vec<_> = if let Some(t) = &tex {
        reader
            .read_tex_coords(t.tex_coord())
            .context("missing texture coordinates")?
            .into_f32()
            .collect()
    } else {
        vec![[0., 0.]; pos.len()]
    };
    ensure!(uv.len() == pos.len(), "UV count mismatch");
    let indices: Vec<_> = reader
        .read_indices()
        .map(|v| v.into_u32().collect())
        .unwrap_or_else(|| (0..pos.len() as u32).collect());
    ensure!(
        !indices.is_empty() && indices.len().is_multiple_of(3) && indices.len() <= 150000,
        "mesh limit is 50000 triangles"
    );
    for i in indices {
        let [x, y, z] = *pos.get(i as usize).context("bad triangle index")?;
        let [u, v] = uv[i as usize];
        ensure!(
            [x, y, z, u, v]
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 10000.),
            "invalid vertex"
        );
        vertices.push([x, y, z, 1., u, v, 0., 0.]);
    }
    let mut result = if let Some(t) = tex {
        let image::Source::View {
            view,
            mime_type: "image/png",
        } = t.texture().source().source()
        else {
            anyhow::bail!("expected embedded PNG")
        };
        super::media::textured(vertices, &bin[view.offset()..view.offset() + view.length()])?
    } else {
        TexturedMesh {
            vertices,
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        }
    };
    let tint = material.base_color_factor();
    if tint != [1.; 4] {
        for (i, v) in result.rgba.iter_mut().enumerate() {
            *v = (*v as f32 * tint[i % 4]) as u8;
        }
    }
    Ok(result)
}
