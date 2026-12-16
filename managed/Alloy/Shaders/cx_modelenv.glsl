// The model view already posed the mesh. Seed the engine outputs before calling the translated stage.
#define vPos vec4(aPos, 1.0)
#define vNormal aNrm
#define vTangent aTangent.xyz
#define fHandedness aTangent.w
#define vCustomColor aPaint
#define vIndex aBoneIdx
#define vWeight aBoneWeight
#define vTcIn aUv
// As in cx_content_v, single-UV layouts alias the bindings but absent sets read zero.
#define vTcIn1 (cxModelHasUvs ? aUv1 : vec2(0.0))
#define vTcIn2 (cxModelHasUvs ? aUv2 : vec2(0.0))
#define vTcIn3 (cxModelHasUvs ? aUv3 : vec2(0.0))
#define vColor aColor
#define worldtimerTimeOfDay uTimeOfDay
#define m_mv cxModelView
#define m_proj cxProjection
#define m_mvp cxModelClip
#define m_normal mat3(cxModelView)
#define texture2D texture
void TransformMainCoordinates() {}
void SetupKeyholeFactors() {}
void SetupViewToSurfaceNormal() { vViewToSurface_n = normalize(vPosView); }
void SetupFog() {}
void SetupLights() {}
