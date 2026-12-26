# The Khronos sample models

Khronos, who write the glTF standard, keep [157 models](https://github.com/KhronosGroup/glTF-Sample-Assets) that show what a glTF file can hold. NoirEngine 0.0.249, whose engine was still in Rust, loaded all of them, and each picture was put next to the one from Khronos. The engine in Noira reads the same files, but not every kind has been tried with it, and it leaves out the pictures for bumps, metal, shade and glow.

All 157 opened then. Most look as they should. This page lists the rest, so that you know what to expect from a model before you use it.

| What a file has | What NoirEngine does | Models |
|---|---|---|
| Glass (`transmission`, `volume`) | See-through and tinted, but it doesn't bend what is behind it, and rough glass doesn't blur | DragonAttenuation, CompareIor, TransmissionRoughnessTest and most others with glass |
| Fabric with a soft sheen (`sheen`) | Drawn without the sheen, so velvet and silk come out too dark | GlamVelvetSofa, ChairDamaskPurplegold, SpecularSilkPouf, the cloth under ToyCar |
| Light inside the material (`scatter`, `diffuse_transmission`) | Left out | ScatteringSkull, ScatterAnemone, DiffuseTransmissionTest |
| Lacquer, brushed metal, colors that change with the angle, specular strength (`clearcoat`, `anisotropy`, `iridescence`, `dispersion`, `specular`, `ior`) | Left out. The surface keeps its color, metal and roughness | ClearCoatTest, AnisotropyDiscTest, IridescenceAbalone, SpecularTest |
| Lights in the file (`lights_punctual`) | Left out. Put a `Light` in the scene | PointLightIntensityTest, DirectionalLight, PlaysetLightTest |
| Animations that change a color or a texture (`animation_pointer`) | Left out. Animations of moving parts play | AnimatedColorsCube, AnimationPointerUVs |
| Points and lines | Left out | MeshPrimitiveModes, PrimitiveModeNormalsTest |
| The older `pbrSpecularGlossiness` materials | Color and roughness are right, and metals come out dark | SpecGlossVsMetalRough |

28 of the 353 files are compressed, by Draco or meshoptimizer, or with KTX2 textures. Since 0.0.292 they load too, and look the same as the plain ones. In graphics memory a KTX2 texture is as large as a PNG of the same size.

A file that is damaged or too large is left out of the picture, with a message that says why. Unpacked, a model's compressed parts can have up to 512 MB, and a picture 4,096 pixels on a side. A model whose picture can't be read is drawn without it. `noir check` finds all of these before you play.
