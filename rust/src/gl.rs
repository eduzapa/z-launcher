#![allow(non_camel_case_types, dead_code)]

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_float, c_int, c_uchar, c_uint, c_void};
use std::ptr;

pub type GLenum = c_uint;
pub type GLboolean = c_uchar;
pub type GLbitfield = c_uint;
pub type GLint = c_int;
pub type GLuint = c_uint;
pub type GLsizei = c_int;
pub type GLfloat = c_float;
pub type GLsizeiptr = isize;

pub const GL_FALSE: GLboolean = 0;
pub const GL_TRUE: GLboolean = 1;
pub const GL_NO_ERROR: GLenum = 0;

pub const GL_COLOR_BUFFER_BIT: GLbitfield = 0x0000_4000;
pub const GL_TRIANGLES: GLenum = 0x0004;
pub const GL_ONE: GLenum = 1;
pub const GL_ONE_MINUS_SRC_ALPHA: GLenum = 0x0303;
pub const GL_BLEND: GLenum = 0x0BE2;
pub const GL_DEPTH_TEST: GLenum = 0x0B71;
pub const GL_CULL_FACE: GLenum = 0x0B44;
pub const GL_UNPACK_ALIGNMENT: GLenum = 0x0CF5;

pub const GL_TEXTURE_EXTERNAL_OES: GLenum = 0x8D65;
pub const GL_TEXTURE_2D: GLenum = 0x0DE1;
pub const GL_TEXTURE0: GLenum = 0x84C0;
pub const GL_TEXTURE1: GLenum = 0x84C1;
pub const GL_UNSIGNED_BYTE: GLenum = 0x1401;
pub const GL_FLOAT: GLenum = 0x1406;
pub const GL_ALPHA: GLenum = 0x1906;
pub const GL_RGBA: GLenum = 0x1908;

pub const GL_TEXTURE_MAG_FILTER: GLenum = 0x2800;
pub const GL_TEXTURE_MIN_FILTER: GLenum = 0x2801;
pub const GL_TEXTURE_WRAP_S: GLenum = 0x2802;
pub const GL_TEXTURE_WRAP_T: GLenum = 0x2803;
pub const GL_LINEAR: GLint = 0x2601;
pub const GL_CLAMP_TO_EDGE: GLint = 0x812F;

pub const GL_ARRAY_BUFFER: GLenum = 0x8892;
pub const GL_STREAM_DRAW: GLenum = 0x88E0;
pub const GL_STATIC_DRAW: GLenum = 0x88E4;

pub const GL_FRAGMENT_SHADER: GLenum = 0x8B30;
pub const GL_VERTEX_SHADER: GLenum = 0x8B31;
pub const GL_COMPILE_STATUS: GLenum = 0x8B81;
pub const GL_LINK_STATUS: GLenum = 0x8B82;
pub const GL_INFO_LOG_LENGTH: GLenum = 0x8B84;

pub const GL_FRAMEBUFFER: GLenum = 0x8D40;
pub const GL_COLOR_ATTACHMENT0: GLenum = 0x8CE0;
pub const GL_FRAMEBUFFER_COMPLETE: GLenum = 0x8CD5;

pub const GL_VENDOR: GLenum = 0x1F00;
pub const GL_RENDERER: GLenum = 0x1F01;
pub const GL_VERSION: GLenum = 0x1F02;
pub const GL_EXTENSIONS: GLenum = 0x1F03;
pub const GL_MAX_TEXTURE_SIZE: GLenum = 0x0D33;

#[link(name = "GLESv2")]
extern "C" {
    pub fn glUniformMatrix4fv(location: GLint, count: GLsizei, transpose: GLboolean, value: *const GLfloat);
    pub fn glReadPixels(x: GLint, y: GLint, w: GLsizei, h: GLsizei, format: GLenum, ty: GLenum, data: *mut c_void);
    pub fn glActiveTexture(texture: GLenum);
    pub fn glAttachShader(program: GLuint, shader: GLuint);
    pub fn glBindAttribLocation(program: GLuint, index: GLuint, name: *const c_char);
    pub fn glBindBuffer(target: GLenum, buffer: GLuint);
    pub fn glBindFramebuffer(target: GLenum, framebuffer: GLuint);
    pub fn glBindTexture(target: GLenum, texture: GLuint);
    pub fn glBlendFunc(sfactor: GLenum, dfactor: GLenum);
    pub fn glBufferData(target: GLenum, size: GLsizeiptr, data: *const c_void, usage: GLenum);
    pub fn glCheckFramebufferStatus(target: GLenum) -> GLenum;
    pub fn glClear(mask: GLbitfield);
    pub fn glClearColor(red: GLfloat, green: GLfloat, blue: GLfloat, alpha: GLfloat);
    pub fn glCompileShader(shader: GLuint);
    pub fn glCreateProgram() -> GLuint;
    pub fn glCreateShader(shader_type: GLenum) -> GLuint;
    pub fn glDeleteBuffers(n: GLsizei, buffers: *const GLuint);
    pub fn glDeleteFramebuffers(n: GLsizei, framebuffers: *const GLuint);
    pub fn glDeleteProgram(program: GLuint);
    pub fn glDeleteShader(shader: GLuint);
    pub fn glDeleteTextures(n: GLsizei, textures: *const GLuint);
    pub fn glDisable(cap: GLenum);
    pub fn glDisableVertexAttribArray(index: GLuint);
    pub fn glDrawArrays(mode: GLenum, first: GLint, count: GLsizei);
    pub fn glEnable(cap: GLenum);
    pub fn glEnableVertexAttribArray(index: GLuint);
    pub fn glFramebufferTexture2D(
        target: GLenum,
        attachment: GLenum,
        textarget: GLenum,
        texture: GLuint,
        level: GLint,
    );
    pub fn glGenBuffers(n: GLsizei, buffers: *mut GLuint);
    pub fn glGenFramebuffers(n: GLsizei, framebuffers: *mut GLuint);
    pub fn glGenTextures(n: GLsizei, textures: *mut GLuint);
    pub fn glGetError() -> GLenum;
    pub fn glGetIntegerv(pname: GLenum, data: *mut GLint);
    pub fn glGetProgramInfoLog(
        program: GLuint,
        buf_size: GLsizei,
        length: *mut GLsizei,
        info_log: *mut c_char,
    );
    pub fn glGetProgramiv(program: GLuint, pname: GLenum, params: *mut GLint);
    pub fn glGetShaderInfoLog(
        shader: GLuint,
        buf_size: GLsizei,
        length: *mut GLsizei,
        info_log: *mut c_char,
    );
    pub fn glGetShaderiv(shader: GLuint, pname: GLenum, params: *mut GLint);
    pub fn glGetString(name: GLenum) -> *const c_uchar;
    pub fn glGetUniformLocation(program: GLuint, name: *const c_char) -> GLint;
    pub fn glLinkProgram(program: GLuint);
    pub fn glPixelStorei(pname: GLenum, param: GLint);
    pub fn glShaderSource(
        shader: GLuint,
        count: GLsizei,
        string: *const *const c_char,
        length: *const GLint,
    );
    pub fn glTexImage2D(
        target: GLenum,
        level: GLint,
        internalformat: GLint,
        width: GLsizei,
        height: GLsizei,
        border: GLint,
        format: GLenum,
        pixel_type: GLenum,
        pixels: *const c_void,
    );
    pub fn glTexParameteri(target: GLenum, pname: GLenum, param: GLint);
    pub fn glTexSubImage2D(
        target: GLenum,
        level: GLint,
        xoffset: GLint,
        yoffset: GLint,
        width: GLsizei,
        height: GLsizei,
        format: GLenum,
        pixel_type: GLenum,
        pixels: *const c_void,
    );
    pub fn glUniform1f(location: GLint, v0: GLfloat);
    pub fn glUniform1i(location: GLint, v0: GLint);
    pub fn glUniform2f(location: GLint, v0: GLfloat, v1: GLfloat);
    pub fn glUniform3f(location: GLint, v0: GLfloat, v1: GLfloat, v2: GLfloat);
    pub fn glUniform4f(location: GLint, v0: GLfloat, v1: GLfloat, v2: GLfloat, v3: GLfloat);
    pub fn glUseProgram(program: GLuint);
    pub fn glVertexAttribPointer(
        index: GLuint,
        size: GLint,
        attr_type: GLenum,
        normalized: GLboolean,
        stride: GLsizei,
        pointer: *const c_void,
    );
    pub fn glViewport(x: GLint, y: GLint, width: GLsizei, height: GLsizei);
}

pub unsafe fn gl_string(name: GLenum) -> String {
    let ptr = glGetString(name);
    if ptr.is_null() {
        return "<null>".to_string();
    }
    CStr::from_ptr(ptr as *const c_char)
        .to_string_lossy()
        .into_owned()
}

pub unsafe fn gl_integer(pname: GLenum) -> GLint {
    let mut value: GLint = 0;
    glGetIntegerv(pname, &mut value);
    value
}

pub unsafe fn uniform_loc(program: GLuint, name: &str) -> GLint {
    let c = CString::new(name).expect("uniform name");
    glGetUniformLocation(program, c.as_ptr())
}

unsafe fn compile_shader(kind: GLenum, src: &str, label: &str) -> Result<GLuint, String> {
    let shader = glCreateShader(kind);
    let c_src = CString::new(src).map_err(|e| format!("{label}: {e}"))?;
    let ptr = c_src.as_ptr();
    glShaderSource(shader, 1, &ptr, ptr::null());
    glCompileShader(shader);
    let mut status = 0;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &mut status);
    if status == 0 {
        let mut len = 0;
        glGetShaderiv(shader, GL_INFO_LOG_LENGTH, &mut len);
        let mut buf = vec![0u8; (len.max(1)) as usize];
        glGetShaderInfoLog(shader, buf.len() as GLsizei, ptr::null_mut(), buf.as_mut_ptr() as *mut c_char);
        let msg = String::from_utf8_lossy(&buf).trim_end_matches('\0').to_string();
        glDeleteShader(shader);
        return Err(format!("shader compile failed ({label}): {msg}"));
    }
    Ok(shader)
}

pub unsafe fn compile_program(
    vert_src: &str,
    frag_src: &str,
    attribs: &[(GLuint, &str)],
    label: &str,
) -> Result<GLuint, String> {
    let vs = compile_shader(GL_VERTEX_SHADER, vert_src, &format!("{label}.vert"))?;
    let fs = match compile_shader(GL_FRAGMENT_SHADER, frag_src, &format!("{label}.frag")) {
        Ok(id) => id,
        Err(e) => {
            glDeleteShader(vs);
            return Err(e);
        }
    };
    let prog = glCreateProgram();
    glAttachShader(prog, vs);
    glAttachShader(prog, fs);
    for &(index, name) in attribs {
        let c_name = CString::new(name).map_err(|e| format!("{label} attrib {name}: {e}"))?;
        glBindAttribLocation(prog, index, c_name.as_ptr());
    }
    glLinkProgram(prog);
    glDeleteShader(vs);
    glDeleteShader(fs);

    let mut status = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut status);
    if status == 0 {
        let mut len = 0;
        glGetProgramiv(prog, GL_INFO_LOG_LENGTH, &mut len);
        let mut buf = vec![0u8; (len.max(1)) as usize];
        glGetProgramInfoLog(prog, buf.len() as GLsizei, ptr::null_mut(), buf.as_mut_ptr() as *mut c_char);
        let msg = String::from_utf8_lossy(&buf).trim_end_matches('\0').to_string();
        glDeleteProgram(prog);
        return Err(format!("program link failed ({label}): {msg}"));
    }
    Ok(prog)
}

pub unsafe fn create_rgba_texture(width: u32, height: u32, pixels: Option<&[u8]>) -> GLuint {
    let mut id = 0;
    glGenTextures(1, &mut id);
    glBindTexture(GL_TEXTURE_2D, id);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
    let data = pixels.map(|p| p.as_ptr() as *const c_void).unwrap_or(ptr::null());
    glTexImage2D(
        GL_TEXTURE_2D,
        0,
        GL_RGBA as GLint,
        width as GLsizei,
        height as GLsizei,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        data,
    );
    id
}

pub unsafe fn update_rgba_texture(id: GLuint, width: u32, height: u32, pixels: &[u8]) {
    glBindTexture(GL_TEXTURE_2D, id);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
    glTexSubImage2D(
        GL_TEXTURE_2D,
        0,
        0,
        0,
        width as GLsizei,
        height as GLsizei,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        pixels.as_ptr() as *const c_void,
    );
}

pub unsafe fn create_alpha_texture(width: u32, height: u32) -> GLuint {
    let mut id = 0;
    glGenTextures(1, &mut id);
    glBindTexture(GL_TEXTURE_2D, id);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
    let zeros = vec![0u8; (width as usize).saturating_mul(height as usize)];
    glTexImage2D(
        GL_TEXTURE_2D,
        0,
        GL_ALPHA as GLint,
        width as GLsizei,
        height as GLsizei,
        0,
        GL_ALPHA,
        GL_UNSIGNED_BYTE,
        zeros.as_ptr() as *const c_void,
    );
    id
}

#[derive(Clone, Copy, Debug)]
pub struct FboTarget {
    pub fbo: GLuint,
    pub tex: GLuint,
    pub width: u32,
    pub height: u32,
}

pub unsafe fn create_fbo_target(width: u32, height: u32) -> Result<FboTarget, String> {
    let tex = create_rgba_texture(width, height, None);
    let mut fbo = 0;
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
    let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    if status != GL_FRAMEBUFFER_COMPLETE {
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(1, &tex);
        return Err(format!("FBO incomplete ({width}x{height}): 0x{status:x}"));
    }
    Ok(FboTarget { fbo, tex, width, height })
}

pub unsafe fn delete_fbo_target(target: FboTarget) {
    glDeleteFramebuffers(1, &target.fbo);
    glDeleteTextures(1, &target.tex);
}
