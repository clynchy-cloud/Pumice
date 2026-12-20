import{Vs as e,Xs as t,js as n,ko as r,zn as i}from"../../chunks/three.module-C7mI4JXP.js";import{FullScreenQuad as a,Pass as o}from"./Pass.js";const s={name:`ConvolutionShader`,defines:{KERNEL_SIZE_FLOAT:`25.0`,KERNEL_SIZE_INT:`25`},uniforms:{tDiffuse:{value:null},uImageIncrement:{value:new e(.001953125,0)},cKernel:{value:[]}},vertexShader:`

		uniform vec2 uImageIncrement;

		varying vec2 vUv;

		void main() {

			vUv = uv - ( ( KERNEL_SIZE_FLOAT - 1.0 ) / 2.0 ) * uImageIncrement;
			gl_Position = projectionMatrix * modelViewMatrix * vec4( position, 1.0 );

		}`,fragmentShader:`

		uniform float cKernel[ KERNEL_SIZE_INT ];

		uniform sampler2D tDiffuse;
		uniform vec2 uImageIncrement;

		varying vec2 vUv;

		void main() {

			vec2 imageCoord = vUv;
			vec4 sum = vec4( 0.0, 0.0, 0.0, 0.0 );

			for( int i = 0; i < KERNEL_SIZE_INT; i ++ ) {

				sum += texture2D( tDiffuse, imageCoord ) * cKernel[ i ];
				imageCoord += uImageIncrement;

			}

			gl_FragColor = sum;

		}`};var c=class e extends o{constructor(o=1,c=25,u=4){super(),this.combineUniforms=n.clone(l.uniforms),this.combineUniforms.strength.value=o,this.materialCombine=new r({name:l.name,uniforms:this.combineUniforms,vertexShader:l.vertexShader,fragmentShader:l.fragmentShader,blending:2,transparent:!0});let f=s;this.convolutionUniforms=n.clone(f.uniforms),this.convolutionUniforms.uImageIncrement.value=e.blurX,this.convolutionUniforms.cKernel.value=d(u),this.materialConvolution=new r({name:f.name,uniforms:this.convolutionUniforms,vertexShader:f.vertexShader,fragmentShader:f.fragmentShader,defines:{KERNEL_SIZE_FLOAT:c.toFixed(1),KERNEL_SIZE_INT:c.toFixed(0)}}),this.needsSwap=!1,this._renderTargetX=new t(1,1,{type:i,depthBuffer:!1}),this._renderTargetX.texture.name=`BloomPass.x`,this._renderTargetY=new t(1,1,{type:i,depthBuffer:!1}),this._renderTargetY.texture.name=`BloomPass.y`,this._fsQuad=new a(null)}render(t,n,r,i,a){a&&t.state.buffers.stencil.setTest(!1),this._fsQuad.material=this.materialConvolution,this.convolutionUniforms.tDiffuse.value=r.texture,this.convolutionUniforms.uImageIncrement.value=e.blurX,t.setRenderTarget(this._renderTargetX),t.clear(),this._fsQuad.render(t),this.convolutionUniforms.tDiffuse.value=this._renderTargetX.texture,this.convolutionUniforms.uImageIncrement.value=e.blurY,t.setRenderTarget(this._renderTargetY),t.clear(),this._fsQuad.render(t),this._fsQuad.material=this.materialCombine,this.combineUniforms.tDiffuse.value=this._renderTargetY.texture,a&&t.state.buffers.stencil.setTest(!0),t.setRenderTarget(r),this.clear&&t.clear(),this._fsQuad.render(t)}setSize(e,t){this._renderTargetX.setSize(e,t),this._renderTargetY.setSize(e,t)}dispose(){this._renderTargetX.dispose(),this._renderTargetY.dispose(),this.materialCombine.dispose(),this.materialConvolution.dispose(),this._fsQuad.dispose()}};const l={name:`CombineShader`,uniforms:{tDiffuse:{value:null},strength:{value:1}},vertexShader:`

		varying vec2 vUv;

		void main() {

			vUv = uv;
			gl_Position = projectionMatrix * modelViewMatrix * vec4( position, 1.0 );

		}`,fragmentShader:`

		uniform float strength;

		uniform sampler2D tDiffuse;

		varying vec2 vUv;

		void main() {

			vec4 texel = texture2D( tDiffuse, vUv );
			gl_FragColor = strength * texel;

		}`};c.blurX=new e(.001953125,0),c.blurY=new e(0,.001953125);function u(e,t){return Math.exp(-(e*e)/(2*t*t))}function d(e){let t=2*Math.ceil(e*3)+1;t>25&&(t=25);let n=(t-1)*.5,r=Array(t),i=0;for(let a=0;a<t;++a)r[a]=u(a-n,e),i+=r[a];for(let e=0;e<t;++e)r[e]/=i;return r}export{c as BloomPass};