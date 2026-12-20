import{Hs as e,Us as t,Xs as n,_a as r,ii as i,js as a,ko as o,na as s,ni as c,ra as l,st as u,zn as d}from"../../chunks/three.module-C7mI4JXP.js";var f=class f extends i{constructor(i,p={}){super(i),this.isRefractor=!0,this.type=`Refractor`,this.camera=new s;let m=this,h=p.color===void 0?new u(8355711):new u(p.color),g=p.textureWidth||512,_=p.textureHeight||512,v=p.clipBias||0,y=p.shader||f.RefractorShader,b=p.multisample===void 0?4:p.multisample,x=this.camera;x.matrixAutoUpdate=!1,x.userData.refractor=!0;let S=new l,C=new c,w=new n(g,_,{samples:b,type:d});this.material=new o({name:y.name===void 0?`unspecified`:y.name,uniforms:a.clone(y.uniforms),vertexShader:y.vertexShader,fragmentShader:y.fragmentShader,transparent:!0}),this.material.uniforms.color.value=h,this.material.uniforms.tDiffuse.value=w.texture,this.material.uniforms.textureMatrix.value=C;let T=(function(){let t=new e,n=new e,r=new c,i=new e,a=new e;return function(e){return t.setFromMatrixPosition(m.matrixWorld),n.setFromMatrixPosition(e.matrixWorld),i.subVectors(t,n),r.extractRotation(m.matrixWorld),a.set(0,0,1),a.applyMatrix4(r),i.dot(a)<0}})(),E=(function(){let t=new e,n=new e,i=new r,a=new e;return function(){m.matrixWorld.decompose(n,i,a),t.set(0,0,1).applyQuaternion(i).normalize(),t.negate(),S.setFromNormalAndCoplanarPoint(t,n)}})(),D=(function(){let e=new l,n=new t,r=new t;return function(t){x.matrixWorld.copy(t.matrixWorld),x.matrixWorldInverse.copy(x.matrixWorld).invert(),x.projectionMatrix.copy(t.projectionMatrix),x.far=t.far,e.copy(S),e.applyMatrix4(x.matrixWorldInverse),n.set(e.normal.x,e.normal.y,e.normal.z,e.constant);let i=x.projectionMatrix;r.x=(Math.sign(n.x)+i.elements[8])/i.elements[0],r.y=(Math.sign(n.y)+i.elements[9])/i.elements[5],r.z=-1,r.w=(1+i.elements[10])/i.elements[14],n.multiplyScalar(2/n.dot(r)),i.elements[2]=n.x,i.elements[6]=n.y,i.elements[10]=n.z+1-v,i.elements[14]=n.w}})();function O(e){C.set(.5,0,0,.5,0,.5,0,.5,0,0,.5,.5,0,0,0,1),C.multiply(e.projectionMatrix),C.multiply(e.matrixWorldInverse),C.multiply(m.matrixWorld)}function k(e,t,n){m.visible=!1;let r=e.getRenderTarget(),i=e.xr.enabled,a=e.shadowMap.autoUpdate;e.xr.enabled=!1,e.shadowMap.autoUpdate=!1,e.setRenderTarget(w),e.autoClear===!1&&e.clear(),e.render(t,x),e.xr.enabled=i,e.shadowMap.autoUpdate=a,e.setRenderTarget(r);let o=n.viewport;o!==void 0&&e.state.viewport(o),m.visible=!0}this.onBeforeRender=function(e,t,n){n.userData.refractor!==!0&&T(n)&&(E(),O(n),D(n),k(e,t,n))},this.getRenderTarget=function(){return w},this.dispose=function(){w.dispose(),m.material.dispose()}}};f.RefractorShader={name:`RefractorShader`,uniforms:{color:{value:null},tDiffuse:{value:null},textureMatrix:{value:null}},vertexShader:`

		uniform mat4 textureMatrix;

		varying vec4 vUv;

		void main() {

			vUv = textureMatrix * vec4( position, 1.0 );
			gl_Position = projectionMatrix * modelViewMatrix * vec4( position, 1.0 );

		}`,fragmentShader:`

		uniform vec3 color;
		uniform sampler2D tDiffuse;

		varying vec4 vUv;

		float blendOverlay( float base, float blend ) {

			return( base < 0.5 ? ( 2.0 * base * blend ) : ( 1.0 - 2.0 * ( 1.0 - base ) * ( 1.0 - blend ) ) );

		}

		vec3 blendOverlay( vec3 base, vec3 blend ) {

			return vec3( blendOverlay( base.r, blend.r ), blendOverlay( base.g, blend.g ), blendOverlay( base.b, blend.b ) );

		}

		void main() {

			vec4 base = texture2DProj( tDiffuse, vUv );
			gl_FragColor = vec4( blendOverlay( base.rgb, color ), 1.0 );

			#include <tonemapping_fragment>
			#include <colorspace_fragment>

		}`};export{f as Refractor};