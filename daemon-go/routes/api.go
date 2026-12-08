package routes

import (
	"net/http"

	"go.laravel.com/routing"
	"go.laravel.com/web"
)

func New(register func(*routing.Router)) (http.Handler, error) {
	router := routing.New()
	register(router)
	handler, err := router.Handler()
	if err != nil {
		return nil, err
	}
	return &web.Kernel{Handler: handler}, nil
}
