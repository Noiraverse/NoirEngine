# The Khronos sample models

Khronos, who write the glTF standard, keep [157 models](https://github.com/KhronosGroup/glTF-Sample-Assets) that show what a glTF file can hold. NoirEngine 0.0.249 loaded all of them, and each picture was put next to the one from Khronos. All 157 open. Most look as they should. This page lists the rest, so that you know what to expect from a model before you use it.

| What a file has | What NoirEngine does | Models |
|---|---|---|
| Glass (`transmission`, `volume`) | See-through and tinted, but it doesn't bend what is behind it, and rough glass doesn't blur | DragonAttenuation, CompareIor, TransmissionRoughnessTest and most others with glass |
| Fabric with a soft sheen (`sheen`) | Drawn without the sheen, so velvet and silk come out too dark | GlamVelvetSofa, ChairDamaskPurplegold, SpecularSilkPouf, the cloth under ToyCar |
| Light inside the material (`scatter`, `diffuse_transmission`) | Left out | ScatteringSkull, ScatterAnemone, DiffuseTransmissionTest |
| Lacquer, brushed metal, colors that change with the angle, specular strength (`clearcoat`, `anisotropy`, `iridescence`, `dispersion`, `specular`, `ior`) | Left out. The surface keeps its color, metal and roughness | ClearCoatTest, AnisotropyDiscTest, IridescenceAbalone, SpecularTest |
| Lights in the file (`lights_punctual`) | Left out. Put a `Light` in the scene | PointLightIntensityTest, DirectionalLight, PlaysetLightTest |
| Shapes that blend into each other (morph targets) | Drawn in the shape the file starts with, and not animated | AnimatedMorphCube, MorphStressTest |
| Animations that change a color or a texture (`animation_pointer`) | Left out. Animations of moving parts play | AnimatedColorsCube, AnimationPointerUVs |
| Curved animation (`CUBICSPLINE`) | Plays in straight lines between its keys | InterpolationTest |
| Points and lines | Left out | MeshPrimitiveModes, PrimitiveModeNormalsTest |
| The older `pbrSpecularGlossiness` materials | Color and roughness are right, and metals come out dark | SpecGlossVsMetalRough |

Some models also come in compressed versions. NoirEngine doesn't read Draco, meshopt or KTX2, so 28 of the 353 files are refused, with a message that names the extension. Export such a model without compression. PNG, JPEG and WebP images work.
